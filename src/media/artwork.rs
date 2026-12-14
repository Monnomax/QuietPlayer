use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use lofty::file::TaggedFileExt;
use lofty::picture::PictureType;

fn detect_album_art_extension(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\xFF\xD8\xFF") {
        Some("jpg")
    } else if data.starts_with(b"\x89PNG\r\n\x1A\n") {
        Some("png")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("gif")
    } else if data.starts_with(b"BM") {
        Some("bmp")
    } else if data.starts_with(b"II*\0") || data.starts_with(b"MM\0*") {
        Some("tif")
    } else {
        None
    }
}

/// Save the original embedded cover in the user cache without resizing it.
pub fn extract_album_art(path: &Path) -> Option<PathBuf> {
    let tagged_file = lofty::read_from_path(path).ok()?;
    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())?;
    let picture = tag
        .get_picture_type(PictureType::CoverFront)
        .or_else(|| tag.pictures().first())?;
    let data = picture.data();
    if data.is_empty() {
        return None;
    }

    let extension = picture
        .mime_type()
        .and_then(|mime_type| mime_type.ext())
        .or_else(|| detect_album_art_extension(data))?;

    let cache_root = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    let artwork_dir = cache_root.join("quiet-player").join("album-art");
    fs::create_dir_all(&artwork_dir).ok()?;

    // Include source path and bytes so a newly selected cover never overwrites
    // an image that may still be open in the external image viewer.
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    data.hash(&mut hasher);
    let artwork_path = artwork_dir.join(format!("cover-{:016x}.{extension}", hasher.finish()));

    if !artwork_path.exists() {
        fs::write(&artwork_path, data).ok()?;
    }
    Some(artwork_path)
}

/// Create a 50 px display thumbnail; retain the original file for external viewing.
pub fn create_artwork_thumbnail(original_path: &Path) -> Option<PathBuf> {
    const THUMBNAIL_SIZE: i32 = 50;

    let stem = original_path.file_stem()?.to_string_lossy();
    let thumbnail_path = original_path.with_file_name(format!("{stem}-50px.png"));
    if thumbnail_path.exists() {
        return Some(thumbnail_path);
    }

    let pixbuf =
        gdk_pixbuf::Pixbuf::from_file_at_scale(original_path, THUMBNAIL_SIZE, THUMBNAIL_SIZE, true)
            .ok()?;
    pixbuf.savev(&thumbnail_path, "png", &[]).ok()?;
    Some(thumbnail_path)
}
