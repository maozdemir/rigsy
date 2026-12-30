use super::{c, Error, FeatureIndex, Session};
use crate::protocol::hidpp::Feature;

// Observed G502 X bootstrap index, documented in docs/LOGITECH.md.
const FEATURE_SET_INDEX: u8 = 1;

#[derive(Default)]
pub(super) struct IndexMap {
    feature_set: Option<FeatureIndex>,
    count: Option<u8>,
    entries: Vec<Feature>,
}

impl IndexMap {
    pub(super) fn index_for(&self, id: u16) -> Option<u8> {
        match id {
            c::ROOT => Some(0),
            // Root bootstraps Feature Set before any other lookups are sent.
            // Its only allowed functions are the two enumeration reads.
            c::FEATURE_SET => self.feature_set.map(|feature| feature.index),
            _ if self
                .count
                .is_some_and(|count| self.entries.len() == usize::from(count) + 1) =>
            {
                self.entries
                    .iter()
                    .find(|feature| feature.id == id)
                    .map(|feature| feature.index)
            }
            _ => None,
        }
    }
}

impl Session<'_> {
    /// Root lookups supply feature versions. Only the independently enumerated
    /// map can authorize a match or report that a feature is absent.
    pub fn feature_index(&mut self, id: u16) -> Result<Option<FeatureIndex>, Error> {
        if !c::allowed(c::LOOKUP, &id.to_be_bytes()) {
            return Err(Error::CommandNotAllowed);
        }
        self.confirm_map()?;
        if id == c::FEATURE_SET {
            return Ok(self.cache.map.feature_set);
        }
        if let Some(&entry) = self.cache.features.get(&id) {
            return Ok(entry);
        }
        let entry = self.lookup(id)?;
        if entry.map(|feature| feature.index) != self.cache.map.index_for(id) {
            self.cache.forget_features();
            self.cache.needs_ping = true;
            return Err(Error::IndexMismatch);
        }
        self.cache.features.insert(id, entry);
        Ok(entry)
    }

    pub fn features(&mut self) -> Result<Vec<Feature>, Error> {
        self.confirm_map()?;
        Ok(self.cache.map.entries.clone())
    }

    fn lookup(&mut self, id: u16) -> Result<Option<FeatureIndex>, Error> {
        let data = self.execute(0, c::LOOKUP, &id.to_be_bytes(), |_| true)?;
        let feature = c::lookup(&data)?;
        Ok((feature.index != 0 || id == c::ROOT).then_some(feature))
    }

    fn confirm_map(&mut self) -> Result<(), Error> {
        let bootstrap = match self.cache.map.feature_set {
            Some(feature) => feature,
            None => {
                let feature = self
                    .lookup(c::FEATURE_SET)?
                    .ok_or(Error::UnsupportedFeature(c::FEATURE_SET))?;
                if feature.index != FEATURE_SET_INDEX {
                    self.cache.needs_ping = true;
                    return Err(Error::IndexMismatch);
                }
                self.cache.map.feature_set = Some(feature);
                feature
            }
        };
        let count = match self.cache.map.count {
            Some(count) => count,
            None => {
                let count =
                    c::first(&self.execute(bootstrap.index, c::FEATURE_COUNT, &[], |_| true)?)?;
                self.cache.map.count = Some(count);
                count
            }
        };
        while self.cache.map.entries.len() <= usize::from(count) {
            let index = self.cache.map.entries.len() as u8;
            let seen = self.cache.map.entries.clone();
            let data = self.execute(bootstrap.index, c::FEATURE_AT, &[index], |data| {
                c::feature(index, data).is_ok_and(|reply| match index {
                    0 => reply.id == c::ROOT,
                    FEATURE_SET_INDEX => reply.id == c::FEATURE_SET,
                    _ => {
                        !matches!(reply.id, c::ROOT | c::FEATURE_SET)
                            && seen.iter().all(|feature| feature.id != reply.id)
                    }
                })
            })?;
            self.cache.map.entries.push(c::feature(index, &data)?);
        }
        if self
            .cache
            .map
            .entries
            .first()
            .is_none_or(|entry| entry.id != c::ROOT)
            || !self
                .cache
                .map
                .entries
                .get(usize::from(bootstrap.index))
                .is_some_and(|entry| entry.id == c::FEATURE_SET)
        {
            self.cache.disconnect();
            return Err(Error::IndexMismatch);
        }
        Ok(())
    }
}
