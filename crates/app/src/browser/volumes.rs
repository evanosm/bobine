//! Disques externes et clés USB montés, par plateforme (0.3, accès rapides).
//!
//! La liste vient de `sysinfo` (déjà utilisé pour la mémoire), qui écarte les partages réseau
//! sur les trois systèmes. On garde ensuite :
//! - macOS : ce qui est monté sous `/Volumes/` (le disque de démarrage n'y est qu'un lien) ;
//! - Linux : `/media/…` et `/run/media/…` (montage automatique des bureaux) ;
//! - Windows : chaque lecteur sauf celui du système (un disque USB se déclare souvent « fixe »).
//!
//! L'identifiant stable vient de l'UUID du volume (macOS : `diskutil`, Linux :
//! `/dev/disk/by-uuid`), du numéro de série (Windows), sinon de nom + système de fichiers +
//! taille (`rules::volume_id`). Il est calculé une fois par point de montage.

use super::rules::{Volume, volume_id};
use std::collections::HashMap;
use std::path::Path;

#[derive(Default)]
pub struct VolumeScanner {
    /// Identifiant déjà calculé, par point de montage.
    ids: HashMap<String, String>,
}

impl VolumeScanner {
    /// Volumes montés en ce moment, triés par nom.
    pub fn scan(&mut self) -> Vec<Volume> {
        let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
            return Vec::new();
        };
        let mut volumes = Vec::new();
        for disk in disks.iter() {
            let mount = disk.mount_point().to_string_lossy().into_owned();
            if !is_user_volume(disk.mount_point()) {
                continue;
            }
            let name = disk.name().to_string_lossy().into_owned();
            let name = if name.is_empty() {
                disk.mount_point()
                    .file_name()
                    .map_or_else(|| mount.clone(), |n| n.to_string_lossy().into_owned())
            } else {
                name
            };
            let file_system = disk.file_system().to_string_lossy().into_owned();
            let total = disk.total_space();
            let disk_serial = disk.id();
            let id = self
                .ids
                .entry(mount.clone())
                .or_insert_with(|| {
                    let serial = stable_serial(disk.mount_point(), disk_serial);
                    volume_id(serial.as_deref(), &name, &file_system, total)
                })
                .clone();
            volumes.push(Volume {
                id,
                name,
                mount,
                removable: disk.is_removable(),
            });
        }
        // Points de montage disparus : leur identifiant sera recalculé au retour.
        self.ids
            .retain(|mount, _| volumes.iter().any(|v| &v.mount == mount));
        volumes.sort_by_key(|v| v.name.to_lowercase());
        volumes
    }
}

#[cfg(target_os = "macos")]
fn is_user_volume(mount: &Path) -> bool {
    mount.starts_with("/Volumes/")
}

#[cfg(target_os = "linux")]
fn is_user_volume(mount: &Path) -> bool {
    mount.starts_with("/media/") || mount.starts_with("/run/media/")
}

#[cfg(target_os = "windows")]
fn is_user_volume(mount: &Path) -> bool {
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let text = mount.to_string_lossy().to_ascii_uppercase();
    !text.starts_with(&system.to_ascii_uppercase())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn is_user_volume(_mount: &Path) -> bool {
    false
}

/// UUID du volume d'après `diskutil info -plist` (aucune autorisation demandée).
#[cfg(target_os = "macos")]
fn stable_serial(mount: &Path, _device: Option<u64>) -> Option<String> {
    let output = std::process::Command::new("/usr/sbin/diskutil")
        .args(["info", "-plist"])
        .arg(mount)
        .output()
        .ok()?;
    plist_string(&String::from_utf8_lossy(&output.stdout), "VolumeUUID")
}

/// UUID du système de fichiers : le lien de `/dev/disk/by-uuid` qui pointe sur le
/// périphérique monté là (lu dans `/proc/self/mounts`).
#[cfg(target_os = "linux")]
fn stable_serial(mount: &Path, _device: Option<u64>) -> Option<String> {
    let mounts = std::fs::read_to_string("/proc/self/mounts").ok()?;
    let mount_text = mount.to_string_lossy();
    let device = mounts.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let device = fields.next()?;
        // Les espaces du point de montage sont écrits `\040` dans ce fichier.
        let point = fields.next()?.replace("\\040", " ");
        (point == mount_text).then(|| device.to_owned())
    })?;
    let device = std::fs::canonicalize(device).ok()?;
    std::fs::read_dir("/dev/disk/by-uuid")
        .ok()?
        .flatten()
        .find(|link| std::fs::canonicalize(link.path()).ok().as_deref() == Some(device.as_path()))
        .map(|link| link.file_name().to_string_lossy().into_owned())
}

/// Numéro de série du volume (donné par `sysinfo` sous Windows).
#[cfg(target_os = "windows")]
fn stable_serial(_mount: &Path, serial: Option<u64>) -> Option<String> {
    serial.map(|s| format!("{s:08x}"))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn stable_serial(_mount: &Path, _device: Option<u64>) -> Option<String> {
    None
}

/// Valeur `<string>` qui suit `<key>name</key>` dans un plist XML.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn plist_string(plist: &str, key: &str) -> Option<String> {
    let marker = format!("<key>{key}</key>");
    let rest = &plist[plist.find(&marker)? + marker.len()..];
    let start = rest.find("<string>")? + "<string>".len();
    let end = rest[start..].find("</string>")?;
    // La valeur doit suivre immédiatement la clé (pas celle d'une autre clé plus loin).
    if rest[..start].trim().len() > "<string>".len() {
        return None;
    }
    Some(rest[start..start + end].trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::plist_string;

    #[test]
    fn the_volume_uuid_is_read_from_diskutil_output() {
        let plist = "<dict>\n\t<key>VolumeName</key>\n\t<string>SFX</string>\n\t<key>VolumeUUID</key>\n\t<string>1C2B-33</string>\n</dict>";
        assert_eq!(
            plist_string(plist, "VolumeUUID").as_deref(),
            Some("1C2B-33")
        );
        assert_eq!(plist_string(plist, "VolumeName").as_deref(), Some("SFX"));
        assert_eq!(plist_string(plist, "DiskUUID"), None);
        // Clé sans chaîne juste après : pas de valeur volée à la clé suivante.
        let odd = "<key>VolumeUUID</key><true/><key>X</key><string>nope</string>";
        assert_eq!(plist_string(odd, "VolumeUUID"), None);
    }
}
