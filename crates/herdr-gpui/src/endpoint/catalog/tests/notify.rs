use super::*;
use gpui::AppContext;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct Holder(gpui::Entity<HerdrWindow>);

impl gpui::Render for Holder {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        gpui::div()
    }
}

#[gpui::test]
fn unchanged_catalog_reconcile_does_not_notify_window(cx: &mut gpui::TestAppContext) {
    let (holder, cx) = cx.add_window_view(|window, cx| {
        Holder(cx.new(|cx| crate::sidebar::layout_tests::fixture_window(window, cx)))
    });
    let view = holder.update(cx, |holder, _| holder.0.clone());
    let notifications = Arc::new(AtomicUsize::new(0));
    let observed = notifications.clone();
    let _sub = cx.update(|_, cx| {
        cx.observe(&view, move |_, _| {
            observed.fetch_add(1, Ordering::Relaxed);
        })
    });

    view.update(cx, |view, cx| {
        view.reconcile_catalog(vec![host("a", true)], cx);
    });
    cx.run_until_parked();
    let after_first = notifications.load(Ordering::Relaxed);
    assert_eq!(after_first, 1);

    view.update(cx, |view, cx| {
        view.reconcile_catalog(vec![host("a", true)], cx);
    });
    cx.run_until_parked();
    assert_eq!(notifications.load(Ordering::Relaxed), after_first);

    let mut renamed = host("a", true);
    renamed.label = "Studio".into();
    view.update(cx, |view, cx| {
        view.reconcile_catalog(vec![renamed], cx);
    });
    cx.run_until_parked();
    assert_eq!(notifications.load(Ordering::Relaxed), after_first + 1);
}
