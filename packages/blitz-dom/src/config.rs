use crate::{HtmlParserProvider, UserAgentStylesheet, node::ImageData};
#[cfg(feature = "devtools")]
use blitz_traits::devtools::DevtoolsProvider;
use blitz_traits::time::Timestamp;
use blitz_traits::{
    navigation::NavigationProvider,
    net::{AbortSignal, NetProvider},
    shell::{ShellProvider, Viewport},
};
use parley::FontContext;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use style::media_queries::MediaType;

/// Shared cache for decoded images and already-registered `@font-face` rules across
/// documents or document rebuilds.
///
/// Reusing the same decoded [`ImageData`] keeps its `peniko::Blob` ID stable across
/// documents so renderers (such as Vello's image atlas) do not accumulate duplicate
/// copies on rebuild, and tracking registered `@font-face` keys prevents unbounded
/// duplicate registrations into a shared [`FontContext`].
#[derive(Default)]
pub struct SharedResourceCache {
    images: Mutex<HashMap<String, ImageData>>,
    fonts: Mutex<HashSet<String>>,
}

impl SharedResourceCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_image(&self, url: &str) -> Option<ImageData> {
        self.images.lock().ok()?.get(url).cloned()
    }

    pub fn insert_image(&self, url: String, image: ImageData) {
        if let Ok(mut map) = self.images.lock() {
            map.insert(url, image);
        }
    }

    /// Marks `key` as registered in the shared font context.
    ///
    /// Returns `true` if `key` was newly inserted (caller should register the font),
    /// or `false` if it was already registered.
    pub fn mark_font_registered(&self, key: String) -> bool {
        self.fonts
            .lock()
            .map(|mut set| set.insert(key))
            .unwrap_or(true)
    }

    pub fn clear_images(&self) {
        if let Ok(mut map) = self.images.lock() {
            map.clear();
        }
    }

    pub fn clear_fonts(&self) {
        if let Ok(mut set) = self.fonts.lock() {
            set.clear();
        }
    }

    pub fn clear(&self) {
        self.clear_images();
        self.clear_fonts();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_resource_cache_dedups_fonts_and_clears_images() {
        let cache = SharedResourceCache::new();
        assert!(cache.mark_font_registered("file:///a.ttf|Plex".into()));
        assert!(!cache.mark_font_registered("file:///a.ttf|Plex".into()));
        cache.clear_fonts();
        assert!(cache.mark_font_registered("file:///a.ttf|Plex".into()));

        cache.insert_image("file:///p1.jpg".into(), ImageData::None);
        assert!(cache.get_image("file:///p1.jpg").is_some());
        cache.clear_images();
        assert!(cache.get_image("file:///p1.jpg").is_none());
    }
}

/// Strategy for Stylo's style traversal during `resolve`.
///
/// `Parallel` traversals are serialised process-wide (Stylo's global pool can
/// only run one traversal at a time), so documents resolving from several
/// threads never run their style traversals concurrently but also never
/// overlap: it only pays off when a single thread resolves all documents
/// (e.g. a UI thread, including nested sub-documents).
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum StyleThreading {
    /// Use Stylo's parallel traversal via its global rayon thread pool.
    Parallel,
    /// Run style traversal sequentially on the calling thread, bypassing
    /// the global pool and its lock. Threads resolving their own documents
    /// run independently of each other.
    #[default]
    Sequential,
}

/// Options used when constructing a [`BaseDocument`](crate::BaseDocument)
pub struct DocumentConfig {
    /// The initial `Viewport`
    pub viewport: Option<Viewport>,
    /// The base url which relative URLs are resolved against
    pub base_url: Option<String>,
    /// User Agent stylesheets, in cascade order. Defaults to `vec![UserAgentStylesheet::default_sheet()]`.
    ///
    /// The list is used as given, so replacing it removes the default sheet unless it is
    /// included, e.g. `vec![UserAgentStylesheet::default_sheet(), custom]`.
    pub ua_stylesheets: Vec<UserAgentStylesheet>,
    /// Net provider to handle network requests for resources
    pub net_provider: Option<Arc<dyn NetProvider>>,
    /// Navigation provider to handle link clicks and form submissions
    pub navigation_provider: Option<Arc<dyn NavigationProvider>>,
    /// Shell provider to redraw requests, clipboard, etc
    pub shell_provider: Option<Arc<dyn ShellProvider>>,
    /// HTML parser provider. Used to parse HTML for setInnerHTML
    pub html_parser_provider: Option<Arc<dyn HtmlParserProvider>>,
    /// Parley `FontContext`
    pub font_ctx: Option<FontContext>,
    /// Optional shared cache for decoded images and registered `@font-face` fonts.
    pub shared_resources: Option<Arc<SharedResourceCache>>,
    /// The CSS media type used to evaluate `@media` rules.
    /// Defaults to [`MediaType::screen`].
    pub media_type: Option<MediaType>,
    /// Strategy for Stylo's style traversal.
    /// Defaults to [`StyleThreading::Sequential`].
    pub style_threading: StyleThreading,
    /// Whether incremental layout is enabled. Defaults to `true`.
    ///
    /// When disabled, every node is treated as damaged on each `resolve` and the
    /// whole tree is reconstructed and laid out from scratch through the same
    /// damage-driven pipeline used by incremental mode.
    pub incremental: Option<bool>,
    /// If set, every sub-resource `Request` blitz-dom creates for this
    /// document will carry this signal. Aborting it cancels every in-flight
    /// fetch tied to this document.
    pub abort_signal: Option<AbortSignal>,
    /// How deeply this document is nested within other documents
    /// (0 for a root document). Used to limit `<iframe>` nesting depth.
    pub subdocument_depth: usize,
    /// The time the document was created, on the embedder's clock. Animation times are
    /// measured from it. Defaults to [`Timestamp::ZERO`].
    pub time_origin: Timestamp,
    /// Devtools provider notified of DOM mutations (e.g. by a remote inspector)
    #[cfg(feature = "devtools")]
    pub devtools_provider: Option<Arc<dyn DevtoolsProvider>>,
}

impl Default for DocumentConfig {
    fn default() -> Self {
        Self {
            viewport: None,
            base_url: None,
            ua_stylesheets: vec![UserAgentStylesheet::default_sheet()],
            net_provider: None,
            navigation_provider: None,
            shell_provider: None,
            html_parser_provider: None,
            font_ctx: None,
            shared_resources: None,
            media_type: None,
            style_threading: StyleThreading::default(),
            incremental: None,
            abort_signal: None,
            subdocument_depth: 0,
            time_origin: Timestamp::ZERO,
            #[cfg(feature = "devtools")]
            devtools_provider: None,
        }
    }
}
