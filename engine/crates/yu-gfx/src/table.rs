use std::rc::Rc;

use crate::error;
use yu_rt::event::ArgValue;
use yu_rt::tables::{ParamDecl, YscmTable};

#[derive(Clone, Debug)]
pub struct ParamTable {
    inner: YscmTable,
   
   
   
   
   
   
    names: Vec<Vec<Option<Rc<str>>>>,
}

impl ParamTable {
    pub fn new(inner: YscmTable) -> Self {
        let mut names = Vec::with_capacity(inner.len());
        for i in 0..inner.len() {
            let row = u8::try_from(i)
                .ok()
                .and_then(|i| inner.command(i))
                .map(|cmd| {
                    cmd.params
                        .iter()
                        .map(|p| {
                           
                            (!p.name.is_empty()).then(|| Rc::from(p.name.as_str()))
                        })
                        .collect()
                })
               
                .unwrap_or_default();
            names.push(row);
        }
        Self { inner, names }
    }

    pub fn from_tables(tables: &yu_rt::TableSet) -> Self {
        Self::new(tables.boot.yscm.clone())
    }

    pub fn inner(&self) -> &YscmTable {
        &self.inner
    }

   
   
   
    #[must_use]
    pub fn names_for(&self, command: &str) -> Option<&[Option<Rc<str>>]> {
        let index = self.inner.index_of(command)?;
        self.names.get(index).map(Vec::as_slice)
    }

    pub fn known(&self, command: &str) -> bool {
        self.inner.index_of(command).is_some()
    }

    pub fn params(&self, command: &str) -> Option<&[ParamDecl]> {
        self.inner
            .index_of(command)
            .and_then(|i| u8::try_from(i).ok())
            .and_then(|i| self.inner.command(i))
            .map(|c| c.params.as_slice())
    }

   
    pub fn param_name(&self, command: &str, slot: u8) -> Option<&str> {
        self.params(command)?
            .get(usize::from(slot))
            .map(|p| p.name.as_str())
            .filter(|n| !n.is_empty())
    }

   
   
    pub fn resolve<'a>(
        &'a self,
        command: &str,
        args: &'a [ArgValue],
    ) -> impl Iterator<Item = ResolvedArg<'a>> + 'a {
       
        let names = self.names_for(command);
        args.iter().map(move |a| ResolvedArg {
            name: names.and_then(|n| n.get(usize::from(a.slot)).and_then(|x| x.as_deref())),
            slot: a.slot,
            value: &a.value,
            offset: a.offset,
        })
    }

   
   
   
   
   
   
   
   
   
   
   
    pub fn validate(&self) -> Result<(), yu_log::Diag> {
        for required in ["CG", "CGACT", "CGEND"] {
            if !self.known(required) {
                return Err(error::fatal(
                    error::code::TABLE_MISSING,
                    format!("ysc.ybn lacks the graphics-domain required command `{required}`"),
                ));
            }
        }
        for i in 0..self.inner.len() {
            let Some(cmd) = u8::try_from(i).ok().and_then(|i| self.inner.command(i)) else {
                continue;
            };
            if cmd.name.is_empty() && i != 0 {
                return Err(error::fatal(
                    error::code::TABLE_MISSING,
                    format!("ysc.ybn: command {i} has an empty name (only the opcode 0 placeholder slot allows that)"),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResolvedArg<'a> {
   
    pub name: Option<&'a str>,
    pub slot: u8,
    pub value: &'a yu_rt::value::Value,
   
   
    pub offset: bool,
}
