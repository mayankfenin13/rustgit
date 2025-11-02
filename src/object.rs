use std::{io::Read, path::Path};
use anyhow::Context;

use crate::Kind;


pub struct Object<R> {
    pub kind:Kind,
    pub expected_size: u64,
    pub reader : R
}

impl Object<()> {
    pub fn blob_from_file(file:impl AsRef<Path>) -> anyhow::Result<Object<impl Read>> {
        let file = file.as_ref();
        let stat = std::fs::metadata(file).with_context(|| format!("stat {}",file.display()))?;
        let file = std::fs::File::open(file).with_context(|| format!("open {}",file.display()))?;
        Ok(Object{
            kind: Kind::Blob,
            expected_size : stat.len(),
            reader: file
        })
    }
}