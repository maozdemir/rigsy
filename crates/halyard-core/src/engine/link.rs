use std::{io, net::SocketAddr};

use super::{
    wire::{self, Message, Reply, Request},
    zmtp::{Connection, Socket},
    Transport, Wait, TIMEOUT,
};

pub(super) struct Link {
    req: Connection,
    sub: Connection,
}

impl Link {
    pub(super) fn connect(
        req: SocketAddr,
        sub: SocketAddr,
        check: &mut dyn FnMut() -> io::Result<()>,
    ) -> Result<Self, String> {
        let connect = |addr, socket, check: &mut dyn FnMut() -> io::Result<()>| {
            Connection::connect_checked(addr, socket, TIMEOUT, check).map_err(link_error)
        };
        let mut req = connect(req, Socket::Req, check)?;
        if req
            .request_checked(wire::GREETING, TIMEOUT, check)
            .map_err(link_error)?
            != wire::GREETING
        {
            return Err("Sound engine did not echo its greeting.".into());
        }
        let mut sub = connect(sub, Socket::Sub, check)?;
        sub.subscribe_checked(wire::TOPIC, check)
            .map_err(link_error)?;
        Ok(Self { req, sub })
    }
}

impl Transport for Link {
    fn call(&mut self, request: Request, wait: Wait<'_>) -> Result<Reply, String> {
        let action = request.action();
        let reply = wait
            .request(&mut self.req, &wire::encode(&Message::Request(request)))
            .map_err(link_error)?;
        match wire::decode(&reply).map_err(|e| e.to_string())? {
            Message::Response(code, reply)
                if code == action
                    || code == 0 && matches!(reply, Reply::Okay | Reply::Error(_)) =>
            {
                Ok(reply)
            }
            _ => Err("Sound engine replied to a different command.".into()),
        }
    }

    fn poll(&mut self, check: &mut dyn FnMut() -> io::Result<()>) -> Result<(), String> {
        // Drain a bounded batch so publication traffic can't hold up settings.
        for _ in 0..16 {
            let Some(bytes) = self.sub.poll_checked(check).map_err(link_error)? else {
                break;
            };
            let _ = wire::notification(&bytes);
        }
        Ok(())
    }
}

fn link_error(error: io::Error) -> String {
    format!("Sound engine connection failed. {error}")
}
