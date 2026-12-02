use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::System::SystemServices::LOCALE_NAME_MAX_LENGTH;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteLocalizedStrings,
    DWRITE_FACTORY_TYPE_SHARED,
};

fn user_locale() -> Vec<u16> {
    let mut locale = vec![0u16; LOCALE_NAME_MAX_LENGTH as usize];
    unsafe {
        let len = GetUserDefaultLocaleName(&mut locale);
        if len > 0 {
            locale.truncate(len as usize);
            return locale;
        }
    }
    "en-US\0".encode_utf16().collect()
}

fn localized_name(names: &IDWriteLocalizedStrings, locale: &[u16]) -> windows::core::Result<String> {
    unsafe {
        let mut index = 0u32;
        let mut exists = BOOL(0);
        names.FindLocaleName(PCWSTR(locale.as_ptr()), &mut index, &mut exists)?;
        if !exists.as_bool() {
            names.FindLocaleName(w!("en-US"), &mut index, &mut exists)?;
        }
        if !exists.as_bool() {
            index = 0;
        }
        let length = names.GetStringLength(index)?;
        let mut buffer = vec![0u16; length as usize + 1];
        names.GetString(index, &mut buffer)?;
        Ok(String::from_utf16_lossy(&buffer[..length as usize]))
    }
}

fn font_list() -> windows::core::Result<Vec<String>> {
    let locale = user_locale();
    let mut result = Vec::new();
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut collection: Option<IDWriteFontCollection> = None;
        factory.GetSystemFontCollection(&mut collection, false)?;
        let collection = collection.unwrap();

        for i in 0..collection.GetFontFamilyCount() {
            let family = collection.GetFontFamily(i)?;
            let names = family.GetFamilyNames()?;
            let name = localized_name(&names, &locale)?;
            if name.is_empty() || name.starts_with('@') {
                continue;
            }
            result.push(name);
        }
    }
    result.sort_by_key(|f| f.to_lowercase());
    result.dedup_by_key(|f| f.to_lowercase());
    Ok(result)
}

#[tauri::command]
pub fn get_system_fonts() -> Vec<String> {
    font_list().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_localized_fonts_without_vertical_variants() {
        let fonts = get_system_fonts();
        assert!(!fonts.is_empty(), "should detect installed fonts");
        assert!(fonts.iter().all(|f| !f.starts_with('@')));
        println!("font count = {}", fonts.len());
        for name in fonts.iter().filter(|f| !f.is_ascii()).take(15) {
            println!("  {}", name);
        }
    }
}
