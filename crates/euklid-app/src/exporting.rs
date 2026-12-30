//! Export as PDF: the document as it is here, unsaved changes included, set on A4 paper in a thread of its own.
use crate::app::{with, App, Pick};
use crate::previews;
use crate::theme::Theme;
use euklid_core::files;
use euklid_core::line_commands::TextView;
use euklid_paint::Color;
use euklid_preview::format::Format;
use euklid_preview::page::export::{export, Request};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Default)]
pub struct Exporting {
    /// Set to call the work off.
    running: Option<Arc<AtomicBool>>,
    /// The last PDF, offered beside the message that names it.
    pub done: Option<PathBuf>,
}

impl App {
    pub fn can_export(&self) -> bool {
        let Some(t) = self.active_tab() else { return false };
        let f = t.file.borrow();
        f.binary.is_none() && matches!(previews::format_of(&f), Some(Format::Markdown | Format::Html | Format::OpenApi | Format::Mermaid | Format::PlantUml | Format::Svg))
    }

    pub fn export_pdf(&mut self) {
        if let Some(stop) = self.exporting.running.take() {
            stop.store(true, Ordering::Relaxed);
            return self.say("The export was called off.");
        }
        if !self.can_export() {
            return self.say("Export as PDF works on documents with a preview, such as Markdown.");
        }
        let Some(file) = self.active_tab().map(|t| t.file.clone()) else { return };
        let (name, own) = (file.borrow().name(), file.borrow().path.clone());
        let stem = Path::new(&name).file_stem().map_or(name.clone(), |s| s.to_string_lossy().into_owned());
        let mut d = rfd::FileDialog::new().set_title("Export as PDF").add_filter("PDF document", &["pdf"]).set_file_name(format!("{stem}.pdf"));
        if let Some(p) = own.as_ref().and_then(|p| p.parent()).or(self.explorer.root()) {
            d = d.set_directory(p);
        }
        self.pick(d, Pick::Save, move |a, p| {
            let mut to = p[0].clone();
            if to.extension().is_none() {
                to.set_extension("pdf");
            }
            if own.as_ref() == Some(&to) {
                return a.tell("Export as PDF", "Choose another name: this one is the document itself.");
            }
            a.start_export(file, to);
        });
    }

    fn start_export(&mut self, file: crate::documents::FileRef, to: PathBuf) {
        let (format, text, title, folder) = {
            let f = file.borrow();
            let Some(format) = previews::format_of(&f) else { return };
            let d = f.doc.borrow();
            if d.buffer().len() > previews::limit(format) {
                drop(d);
                return self.tell("Export as PDF", &format!("The document is larger than {} MiB.", previews::limit(format) >> 20));
            }
            let text = d.text();
            (format, text, f.name(), f.path.as_ref().and_then(|p| p.parent().map(Path::to_owned)))
        };
        // Paper is white, whatever the window is.
        let mut theme = previews::page_theme(&Theme::load("Light"));
        theme.background = Color::hex("#FFFFFF").unwrap();
        let code = self.settings.editor_font_family.clone();
        let stop = Arc::new(AtomicBool::new(false));
        self.exporting.running = Some(stop.clone());
        self.exporting.done = None;
        self.say(format!("Exporting {}…", to.file_name().unwrap_or_default().to_string_lossy()));
        let work = move || {
            euklid_paint::with_text(|t| t.set_code_family(&code));
            let r = Request { blocks: previews::blocks(format, &text), theme, folder, title };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| export(r, &stop))).unwrap_or_else(|_| Err("The document could not be laid out.".into()));
            let result = match result {
                Ok(Some((bytes, pages))) if !stop.load(Ordering::Relaxed) => {
                    files::write_atomically(&to, &bytes).map(|_| Some(pages)).map_err(|e| format!("{} could not be written: {e}", to.display()))
                }
                Ok(_) => Ok(None),
                Err(e) => Err(e),
            };
            let _ = slint::invoke_from_event_loop(move || with(move |a| a.exported(&stop, to, result)));
        };
        // Deeply nested documents recurse deeply.
        if std::thread::Builder::new().name("export".into()).stack_size(32 << 20).spawn(work).is_err() {
            self.exporting.running = None;
        }
    }

    fn exported(&mut self, stop: &Arc<AtomicBool>, to: PathBuf, result: Result<Option<usize>, String>) {
        if self.exporting.running.as_ref().is_none_or(|r| !Arc::ptr_eq(r, stop)) {
            return;
        }
        self.exporting.running = None;
        match result {
            Ok(Some(pages)) => {
                self.say(format!("Exported {} ({pages} {}).", to.display(), if pages == 1 { "page" } else { "pages" }));
                self.exporting.done = Some(to);
                self.touch_chrome();
            }
            Ok(None) => {}
            Err(e) => self.tell("Export as PDF", &e),
        }
    }
}
