use crate::error::{Error, Result};
use crate::fetch::Fetch;

pub const LOAD_MORE_MARGIN: f32 = 320.0;

pub trait Page {
    type Item;

    fn items(&self) -> &[Self::Item];
    fn cursor(&self) -> Option<&str>;
    fn extend(&mut self, next: Self);
}

impl<T> Page for nero_extensions::types::Page<T> {
    type Item = T;

    fn items(&self) -> &[Self::Item] {
        &self.items
    }

    fn cursor(&self) -> Option<&str> {
        self.cursor.as_deref()
    }

    fn extend(&mut self, next: Self) {
        self.items.extend(next.items);
        self.cursor = next.cursor;
    }
}

pub struct Paginated<T> {
    loading_more: bool,
    data: Fetch<T>,
    error: Option<Error>,
}

impl<T> Default for Paginated<T> {
    fn default() -> Self {
        Self {
            loading_more: false,
            data: Fetch::default(),
            error: None,
        }
    }
}

impl<T: Page> Paginated<T> {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn can_load_more(&self) -> bool {
        !self.is_loading()
            && self.error.is_none()
            && self.data.loaded().and_then(Page::cursor).is_some()
    }

    pub fn is_loading(&self) -> bool {
        self.loading_more || matches!(self.data, Fetch::Loading)
    }

    pub fn is_loading_more(&self) -> bool {
        self.loading_more
    }

    pub fn start_loading_more(&mut self) -> Option<String> {
        if !self.can_load_more() {
            return None;
        }

        let cursor = self.data.loaded()?.cursor()?.to_owned();
        self.loading_more = true;

        Some(cursor)
    }

    pub fn error(&self) -> Option<&Error> {
        match &self.data {
            Fetch::Failed(error) => Some(error),
            _ => self.error.as_ref(),
        }
    }

    pub fn retry(&mut self) -> Option<Option<String>> {
        self.error()?;
        self.error = None;

        if matches!(self.data, Fetch::Failed(_)) {
            self.data = Fetch::Loading;
            Some(None)
        } else {
            self.start_loading_more().map(Some)
        }
    }

    pub fn loaded(&mut self, result: Result<T>) {
        let was_loading_more = self.loading_more;
        self.loading_more = false;
        self.error = None;

        match (&mut self.data, result) {
            (Fetch::Loaded(current), Ok(next)) if was_loading_more => {
                current.extend(next);
            }
            (Fetch::Loaded(_), Err(error)) if was_loading_more => self.error = Some(error),
            (_, result) => self.data = result.into(),
        }
    }

    pub fn items(&self) -> impl Iterator<Item = &T::Item> {
        self.data
            .loaded()
            .into_iter()
            .flat_map(|data| data.items().iter())
    }

    pub fn data(&self) -> &Fetch<T> {
        &self.data
    }
}

#[cfg(test)]
mod tests {
    use super::{Page, Paginated};
    use crate::error::Error;

    #[derive(Debug, PartialEq, Eq)]
    struct TestPage {
        items: Vec<u8>,
        cursor: Option<String>,
    }

    impl Page for TestPage {
        type Item = u8;

        fn items(&self) -> &[Self::Item] {
            &self.items
        }

        fn cursor(&self) -> Option<&str> {
            self.cursor.as_deref()
        }

        fn extend(&mut self, next: Self) {
            self.items.extend(next.items);
            self.cursor = next.cursor;
        }
    }

    #[test]
    fn loading_more_uses_returned_cursor() {
        let mut pages = Paginated::default();
        pages.loaded(Ok(TestPage {
            items: vec![1],
            cursor: Some("next-page".into()),
        }));

        assert_eq!(pages.start_loading_more().as_deref(), Some("next-page"));
        pages.loaded(Ok(TestPage {
            items: vec![2],
            cursor: None,
        }));

        assert_eq!(pages.items().copied().collect::<Vec<_>>(), vec![1, 2]);
        assert!(!pages.can_load_more());
    }

    #[test]
    fn loading_more_failure_preserves_items_and_cursor() {
        let mut pages = Paginated::default();
        pages.loaded(Ok(TestPage {
            items: vec![1],
            cursor: Some("next-page".into()),
        }));

        assert_eq!(pages.start_loading_more().as_deref(), Some("next-page"));
        pages.loaded(Err(Error::Server("unavailable".into())));

        assert_eq!(pages.items().copied().collect::<Vec<_>>(), vec![1]);
        assert!(pages.error().is_some());
        assert!(!pages.can_load_more());
        assert_eq!(pages.start_loading_more(), None);
        assert_eq!(pages.retry(), Some(Some("next-page".into())));
        assert!(pages.is_loading_more());
        assert!(pages.error().is_none());
        assert_eq!(pages.retry(), None);

        pages.loaded(Ok(TestPage {
            items: vec![2],
            cursor: None,
        }));

        assert_eq!(pages.items().copied().collect::<Vec<_>>(), vec![1, 2]);
        assert!(pages.error().is_none());
        assert!(!pages.can_load_more());
    }
}
