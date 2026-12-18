//! Code-signature inspection for downloaded executables.
//!
//! * everywhere: reads the PE header and reports whether an Authenticode signature is *embedded*
//! * on Windows: additionally asks PowerShell's `Get-AuthenticodeSignature` to *validate* it
//!
//! Many small freeware tools are unsigned, so this is informational by default;
//! `--require-signed` turns it into a gate.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Some(true) = PE with an embedded certificate table, Some(false) = PE without, None = not a PE file.
pub fn pe_signature_present(path: &Path) -> Option<bool> {
    let mut f = File::open(path).ok()?;
    let mut dos = [0u8; 64];
    f.read_exact(&mut dos).ok()?;
    if &dos[..2] != b"MZ" {
        return None;
    }
    let pe = u32::from_le_bytes(dos[0x3C..0x40].try_into().ok()?) as u64;
    f.seek(SeekFrom::Start(pe)).ok()?;
    let mut hdr = [0u8; 4 + 20 + 2];
    f.read_exact(&mut hdr).ok()?;
    if &hdr[..4] != b"PE\0\0" {
        return None;
    }
    let magic = u16::from_le_bytes([hdr[24], hdr[25]]);
    let dd = match magic {
        0x10b => 96,
        0x20b => 112,
        _ => return None,
    };
    // security directory = data directory #4 (8 bytes each: RVA/offset + size)
    f.seek(SeekFrom::Start(pe + 24 + dd + 4 * 8)).ok()?;
    let mut e = [0u8; 8];
    f.read_exact(&mut e).ok()?;
    let (off, size) = (
        u32::from_le_bytes(e[..4].try_into().ok()?),
        u32::from_le_bytes(e[4..].try_into().ok()?),
    );
    Some(off != 0 && size != 0)
}

#[cfg(windows)]
fn validate(path: &Path) -> Option<String> {
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-AuthenticodeSignature -LiteralPath $env:VALIZA_P).Status",
        ])
        .env("VALIZA_P", path)
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

#[cfg(not(windows))]
fn validate(_path: &Path) -> Option<String> {
    None
}

#[derive(Debug, Clone)]
pub struct SigInfo {
    pub embedded: Option<bool>,
    /// "Valid", "NotSigned", "HashMismatch", "UnknownError" … (Windows only)
    pub validated: Option<String>,
}

impl SigInfo {
    pub fn of(path: &Path) -> SigInfo {
        let embedded = pe_signature_present(path);
        let validated = if embedded == Some(true) {
            validate(path)
        } else {
            None
        };
        SigInfo {
            embedded,
            validated,
        }
    }

    /// Valid on Windows; on other systems an embedded signature is the best we can show.
    pub fn trusted(&self) -> bool {
        match (&self.validated, self.embedded) {
            (Some(v), _) => v == "Valid",
            (None, Some(true)) => !cfg!(windows),
            _ => false,
        }
    }

    pub fn label(&self) -> String {
        match (&self.validated, self.embedded) {
            (Some(v), _) => format!("Authenticode: {v}"),
            (None, Some(true)) => "semnătură încorporată (nevalidată pe acest sistem)".into(),
            (None, Some(false)) => "nesemnat".into(),
            (None, None) => "nu este un executabil PE".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_pe(signed: bool, magic: u16) -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        b[..2].copy_from_slice(b"MZ");
        b[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x80 + 24..0x80 + 26].copy_from_slice(&magic.to_le_bytes());
        let dd = if magic == 0x20b { 112 } else { 96 };
        if signed {
            let at = 0x80 + 24 + dd + 32;
            b[at..at + 4].copy_from_slice(&0x300u32.to_le_bytes());
            b[at + 4..at + 8].copy_from_slice(&0x80u32.to_le_bytes());
        }
        b
    }

    #[test]
    fn detects_embedded_signature() {
        let d = std::env::temp_dir().join(format!("valiza-sig-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (signed, magic) in [(true, 0x20b), (false, 0x20b), (true, 0x10b), (false, 0x10b)] {
            let p = d.join("t.exe");
            std::fs::write(&p, fake_pe(signed, magic)).unwrap();
            assert_eq!(pe_signature_present(&p), Some(signed), "magic {magic:#x}");
        }
        std::fs::write(d.join("x.txt"), b"hello").unwrap();
        assert_eq!(pe_signature_present(&d.join("x.txt")), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
