// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavBackStack.kt and NavBackStackSaverTest.kt (Apache-2.0).

use super::{NavBackStack, NavController};

impl<K> NavController<K> {
    /// Serialize the complete logical stack in order, including repeated destinations.
    /// The application supplies its route serializer, for example `serde_json::to_string`.
    /// Display entry IDs and transient gestures stay with [`super::NavDisplay`].
    pub fn try_save_state_with<E>(
        &self,
        encode: impl FnOnce(&[K]) -> Result<String, E>,
    ) -> Result<String, E> {
        encode(&self.back_stack)
    }

    /// Replace the stack only after the entire list has decoded successfully.
    /// An empty list is valid. A decoder error leaves the current stack intact.
    /// Applications using JSON can pass `serde_json::from_str` and configure their
    /// route types to tolerate unknown fields, as the Kotlin saver does.
    pub fn try_restore_state_with<'a, E>(
        &mut self,
        encoded: &'a str,
        decode: impl FnOnce(&'a str) -> Result<NavBackStack<K>, E>,
    ) -> Result<(), E> {
        self.back_stack = decode(encoded)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Eq)]
    enum Route {
        Home,
        Detail(u32),
        Unsaved,
    }

    // A small route codec exercises both fallible directions without requiring
    // a particular serialization crate or Clone on destination keys.
    fn encode(stack: &[Route]) -> Result<String, &'static str> {
        stack
            .iter()
            .map(|key| match key {
                Route::Home => Ok("home".to_owned()),
                Route::Detail(id) => Ok(format!("detail/{id}")),
                Route::Unsaved => Err("unsavable route"),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(|routes| routes.join(","))
    }

    fn decode(text: &str) -> Result<NavBackStack<Route>, &'static str> {
        if text.is_empty() {
            return Ok(vec![]);
        }
        text.split(',')
            .map(|key| match key {
                "home" => Ok(Route::Home),
                other => other
                    .strip_prefix("detail/")
                    .ok_or("unknown route")?
                    .parse()
                    .map(Route::Detail)
                    .map_err(|_| "bad detail ID"),
            })
            .collect()
    }

    #[test]
    fn mixed_routes_keep_arguments_order_and_duplicate_visits() {
        let mut nav = NavController::new(Route::Home);
        nav.push(Route::Detail(42));
        nav.push(Route::Detail(42));
        let saved = nav.try_save_state_with(encode).unwrap();
        assert_eq!(saved, "home,detail/42,detail/42");
        let mut restored = NavController::new(Route::Unsaved);
        restored.try_restore_state_with(&saved, decode).unwrap();
        assert_eq!(nav, restored);
        assert!(restored.pop());
        assert_eq!(restored.current(), Some(&Route::Detail(42)));
    }

    #[test]
    fn empty_stack_replaces_seed_and_can_be_reused() {
        let empty = NavController { back_stack: vec![] };
        let saved = empty.try_save_state_with(encode).unwrap();
        let mut restored = NavController::new(Route::Home);
        restored.try_restore_state_with(&saved, decode).unwrap();
        assert_eq!(restored.current(), None);
        restored.replace(Route::Detail(7));
        assert_eq!(restored.back_stack, [Route::Detail(7)]);
    }

    #[test]
    fn errors_propagate_without_dropping_or_partially_restoring_routes() {
        let mut nav = NavController::new(Route::Home);
        nav.push(Route::Unsaved);
        assert_eq!(nav.try_save_state_with(encode), Err("unsavable route"));
        assert_eq!(
            nav.try_restore_state_with("home,detail/9,new-route", decode),
            Err("unknown route")
        );
        assert_eq!(
            nav.try_restore_state_with("home,detail/invalid", decode),
            Err("bad detail ID")
        );
        assert_eq!(nav.back_stack, [Route::Home, Route::Unsaved]);
    }
}
