use super::tabs_attention::{five_tabs, listed};
use super::*;
use crate::preferences::{TabsSort, TabsView};
use herdr_client::protocol::AgentStatus;

#[gpui::test]
fn surface_only_redraw_skips_attention_settle_until_window_notifies(cx: &mut gpui::TestAppContext) {
    let (view, cx) = five_tabs(cx);
    cx.run_until_parked();
    assert!(
        !view.read_with(cx, |view, _| view.attention_dirty),
        "initial settle clears dirty flag"
    );
    let before = view.read_with(cx, |view, _| listed(view));

    view.update(cx, |view, cx| {
        Arc::make_mut(view.live.snapshot.as_mut().unwrap()).tabs[4].agent_status =
            AgentStatus::Blocked;
        view.redraw_terminal(cx);
    });
    cx.run_until_parked();
    assert!(!view.read_with(cx, |view, _| view.attention_dirty));
    assert_eq!(
        view.read_with(cx, |view, _| view.attention.place("local", "t4", 0).rank),
        view.read_with(cx, |view, _| view.attention.place("local", "t3", 0).rank),
        "surface-only redraw leaves settled attention rank untouched"
    );

    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(!view.read_with(cx, |view, _| view.attention_dirty));
    let after = view.read_with(cx, |view, _| listed(view));
    assert_ne!(after, before);
    assert_eq!(after[0], "t4");
}

#[gpui::test]
fn cached_key_sort_preserves_stable_tie_order_across_views_and_sorts(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = five_tabs(cx);
    view.update(cx, |view, _| {
        Arc::make_mut(view.live.snapshot.as_mut().unwrap()).tabs[4].agent_status =
            AgentStatus::Blocked;
        view.settle_attention();
    });
    for tabs_view in [TabsView::Device, TabsView::All, TabsView::ByDevice] {
        for sort in [TabsSort::Manual, TabsSort::Attention] {
            let order = view.update(cx, |view, _| {
                view.sidebar_tabs_view = tabs_view;
                view.sidebar_tabs_sort = sort;
                listed(view)
            });
            match sort {
                TabsSort::Manual => assert_eq!(order, ["t0", "t1", "t2", "t3", "t4"]),
                TabsSort::Attention => assert_eq!(order, ["t4", "t0", "t1", "t2", "t3"]),
            }
        }
    }
}
