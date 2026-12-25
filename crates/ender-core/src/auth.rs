//! Perfiles locales: un nombre y su UUID sin conexión.
use crate::{Ctx, Error, Result, fsx, t};
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub name: String,
    pub uuid: String,
    /// Fichero dentro de `skins/`.
    #[serde(default)]
    pub skin: String,
    #[serde(default)]
    pub slim: bool,
    /// Capa local, también dentro de `skins/`.
    #[serde(default)]
    pub cape: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Accounts {
    pub schema: u32,
    #[serde(default)]
    pub active: String,
    #[serde(default)]
    pub profiles: Vec<Profile>,
}

/// UUID v3 (MD5) de `OfflinePlayer:<nombre>`, como lo calcula el propio juego.
pub fn offline_uuid(name: &str) -> String {
    use md5::Digest;
    let mut b: [u8; 16] = md5::Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
    b[6] = b[6] & 0x0f | 0x30;
    b[8] = b[8] & 0x3f | 0x80;
    let h = fsx::hex(&b);
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}
pub fn valid_name(n: &str) -> bool {
    (3..=16).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl Accounts {
    pub fn load(ctx: &Ctx) -> Self {
        fsx::read_json(&ctx.paths.accounts()).unwrap_or(Accounts { schema: 1, ..Default::default() })
    }
    pub fn save(&self, ctx: &Ctx) -> Result<()> {
        fsx::write_json(&ctx.paths.accounts(), self)
    }
    pub fn active(&self) -> Option<&Profile> {
        self.get(&self.active).or(self.profiles.first())
    }
    pub fn get(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.name == name)
    }
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Profile> {
        self.profiles.iter_mut().find(|p| p.name == name)
    }
    fn check(&self, name: &str, except: &str) -> Result<()> {
        if !valid_name(name) {
            return Err(Error::user(
                t!("Ese nombre no sirve.", "That name won't work."),
                t!("Usa de 3 a 16 letras, números o _.", "Use 3 to 16 letters, digits or _."),
            ));
        }
        if self.profiles.iter().any(|p| p.name != except && p.name.eq_ignore_ascii_case(name)) {
            return Err(Error::user(
                t!("Ya tienes un perfil llamado {}.", "You already have a profile named {}.", name),
                t!("Elige otro nombre.", "Pick another name."),
            ));
        }
        Ok(())
    }
    pub fn add(&mut self, name: &str) -> Result<()> {
        self.check(name, "")?;
        self.profiles.push(Profile { name: name.into(), uuid: offline_uuid(name), skin: String::new(), slim: false, cape: String::new() });
        self.active = name.into();
        Ok(())
    }
    pub fn rename(&mut self, old: &str, new: &str) -> Result<()> {
        self.check(new, old)?;
        if let Some(p) = self.get_mut(old) {
            p.name = new.into();
            p.uuid = offline_uuid(new);
        }
        if self.active == old {
            self.active = new.into();
        }
        Ok(())
    }
    pub fn remove(&mut self, name: &str) {
        self.profiles.retain(|p| p.name != name);
        if self.active == name {
            self.active = self.profiles.first().map(|p| p.name.clone()).unwrap_or_default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uuids() {
        assert_eq!(offline_uuid("Notch"), "b50ad385-829d-3141-a216-7e7d7539ba7f");
        assert_eq!(offline_uuid("Jugador").as_bytes()[14], b'3');
    }
    #[test]
    fn names() {
        for ok in ["abc", "Jugador_1", "ABCDEFGHIJKLMNOP"] {
            assert!(valid_name(ok));
        }
        for bad in ["ab", "con espacio", "ñandu", "ABCDEFGHIJKLMNOPQ", "a-b-c", ""] {
            assert!(!valid_name(bad));
        }
        let mut a = Accounts::default();
        a.add("Uno").unwrap();
        assert!(a.add("uno").is_err());
        a.rename("Uno", "UNO").unwrap();
        assert_eq!(a.active, "UNO");
    }
}
