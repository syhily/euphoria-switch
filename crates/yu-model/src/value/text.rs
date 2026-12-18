use super::*;

impl VariableStore {
    pub fn store_text(&self) -> String {
        let mut out = String::new();
        for (var, slot) in self.iter() {
            self.push_store_row(var, slot, &mut out);
            out.push('\n');
        }
        out
    }

    pub fn store_fingerprint(&self) -> String {
        let mut fingerprint = [0u8; 32];
        for (var, slot) in self.iter() {
            let mut row = String::new();
            self.push_store_row(var, slot, &mut row);
            let digest = crate::sysvar_abi::sha256_hex(row.as_bytes());
            for index in 0..32 {
                fingerprint[index] ^= u8::from_str_radix(&digest[index * 2..index * 2 + 2], 16)
                    .expect("sha256 hex digit");
            }
        }
        fingerprint
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}
