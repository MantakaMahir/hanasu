//! The system dialogs for choosing media files and for saving exports.

use crate::dashboard::Dashboard;
use crate::media::EXTENSIONS;
use std::path::PathBuf;

const PICK_TITLE: &str = "Choose audio or video files";

impl Dashboard {
    #[cfg(windows)]
    pub fn pick_media(&self) -> Result<Vec<PathBuf>, &'static str> {
        use crate::settings::wide;
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::UI::Controls::Dialogs::*;

        let mut buffer = vec![0_u16; 262_144];
        let patterns = EXTENSIONS
            .iter()
            .map(|extension| format!("*.{extension}"))
            .collect::<Vec<_>>()
            .join(";");
        let filter = wide(&format!("Audio and video\0{patterns}\0All files\0*.*\0"));
        let title = wide(PICK_TITLE);
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd(),
            lpstrFilter: filter.as_ptr(),
            lpstrFile: buffer.as_mut_ptr(),
            nMaxFile: buffer.len() as u32,
            lpstrTitle: title.as_ptr(),
            Flags: OFN_FILEMUSTEXIST
                | OFN_PATHMUSTEXIST
                | OFN_NOCHANGEDIR
                | OFN_EXPLORER
                | OFN_ALLOWMULTISELECT,
            ..Default::default()
        };
        if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
            return if unsafe { CommDlgExtendedError() } == 0 {
                Ok(Vec::new())
            } else {
                Err("Couldn't open the file picker. Choose fewer files at once.")
            };
        }
        // One file comes back as a full path. Several come back as the folder, then each name.
        let names: Vec<PathBuf> = buffer
            .split(|&unit| unit == 0)
            .take_while(|name| !name.is_empty())
            .map(|name| std::ffi::OsString::from_wide(name).into())
            .collect();
        Ok(match names.split_first() {
            Some((folder, files)) if !files.is_empty() => {
                files.iter().map(|file| folder.join(file)).collect()
            }
            _ => names,
        })
    }

    #[cfg(windows)]
    pub fn pick_save(
        &self,
        name: &str,
        label: &str,
        extension: &str,
    ) -> Result<Option<PathBuf>, &'static str> {
        use crate::settings::wide;
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::UI::Controls::Dialogs::*;

        let mut buffer = vec![0_u16; 32_768];
        for (slot, unit) in buffer.iter_mut().zip(name.encode_utf16().take(1_000)) {
            *slot = unit;
        }
        let filter = wide(&format!("{label}\0*.{extension}\0"));
        let default_extension = wide(extension);
        let title = wide("Export");
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd(),
            lpstrFilter: filter.as_ptr(),
            lpstrFile: buffer.as_mut_ptr(),
            nMaxFile: buffer.len() as u32,
            lpstrTitle: title.as_ptr(),
            lpstrDefExt: default_extension.as_ptr(),
            Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
            ..Default::default()
        };
        if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
            return if unsafe { CommDlgExtendedError() } == 0 {
                Ok(None)
            } else {
                Err("Couldn't open the save dialog.")
            };
        }
        let len = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        Ok(Some(std::ffi::OsString::from_wide(&buffer[..len]).into()))
    }

    #[cfg(target_os = "macos")]
    pub fn pick_media(&self) -> Result<Vec<PathBuf>, &'static str> {
        use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
        use objc2_foundation::{NSArray, NSString};

        let error = "Couldn't open the file picker.";
        let panel = NSOpenPanel::openPanel(objc2::MainThreadMarker::new().ok_or(error)?);
        panel.setPrompt(Some(&NSString::from_str("Transcribe")));
        panel.setMessage(Some(&NSString::from_str(PICK_TITLE)));
        panel.setAllowsMultipleSelection(true);
        let types: Vec<_> = EXTENSIONS
            .iter()
            .map(|extension| NSString::from_str(extension))
            .collect();
        #[allow(deprecated)] // The replacement needs another framework for the same filter.
        panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&types)));
        if panel.runModal() != NSModalResponseOK {
            return Ok(Vec::new());
        }
        Ok(panel
            .URLs()
            .to_vec()
            .into_iter()
            .filter_map(|url| url.path())
            .map(|path| path.to_string().into())
            .collect())
    }

    #[cfg(target_os = "macos")]
    pub fn pick_save(
        &self,
        name: &str,
        _label: &str,
        extension: &str,
    ) -> Result<Option<PathBuf>, &'static str> {
        use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
        use objc2_foundation::{NSArray, NSString};

        let error = "Couldn't open the save dialog.";
        let panel = NSSavePanel::savePanel(objc2::MainThreadMarker::new().ok_or(error)?);
        panel.setNameFieldStringValue(&NSString::from_str(name));
        #[allow(deprecated)] // The replacement needs another framework for the same filter.
        panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&[NSString::from_str(
            extension,
        )])));
        if panel.runModal() != NSModalResponseOK {
            return Ok(None);
        }
        panel
            .URL()
            .and_then(|url| url.path())
            .map(|path| Some(path.to_string().into()))
            .ok_or("Choose a folder on this Mac.")
    }

    #[cfg(target_os = "linux")]
    pub fn pick_media(&self) -> Result<Vec<PathBuf>, &'static str> {
        use gtk::prelude::{FileChooserExt, NativeDialogExt};
        use tao::platform::unix::WindowExtUnix;

        let dialog = gtk::FileChooserNative::new(
            Some(PICK_TITLE),
            Some(self.window().gtk_window()),
            gtk::FileChooserAction::Open,
            Some("Transcribe"),
            Some("Cancel"),
        );
        dialog.set_select_multiple(true);
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Audio and video"));
        for extension in EXTENSIONS {
            // GTK matches case-sensitively, so accept MP3 as well as mp3.
            let pattern: String = extension
                .chars()
                .map(|character| {
                    format!(
                        "[{}{}]",
                        character.to_ascii_lowercase(),
                        character.to_ascii_uppercase()
                    )
                })
                .collect();
            filter.add_pattern(&format!("*.{pattern}"));
        }
        dialog.add_filter(filter);
        let all = gtk::FileFilter::new();
        all.set_name(Some("All files"));
        all.add_pattern("*");
        dialog.add_filter(all);
        if dialog.run() == gtk::ResponseType::Accept {
            Ok(dialog.filenames())
        } else {
            Ok(Vec::new())
        }
    }

    #[cfg(target_os = "linux")]
    pub fn pick_save(
        &self,
        name: &str,
        label: &str,
        extension: &str,
    ) -> Result<Option<PathBuf>, &'static str> {
        use gtk::prelude::{FileChooserExt, NativeDialogExt};
        use tao::platform::unix::WindowExtUnix;

        let dialog = gtk::FileChooserNative::new(
            Some("Export"),
            Some(self.window().gtk_window()),
            gtk::FileChooserAction::Save,
            Some("Export"),
            Some("Cancel"),
        );
        dialog.set_do_overwrite_confirmation(true);
        dialog.set_current_name(name);
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(label));
        filter.add_pattern(&format!("*.{extension}"));
        dialog.add_filter(filter);
        if dialog.run() == gtk::ResponseType::Accept {
            Ok(dialog.filename())
        } else {
            Ok(None)
        }
    }
}
