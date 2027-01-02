import QtQuick
import QtQuick.Controls.Basic

// Scrolls controls that are higher than there is room for, so that whatever the keys reach is in view.
ScrollView {
    id: root

    // What the content may reach over its edges by; the view cuts off the rest.
    readonly property real slack: 8
    // What to show with the next frame. One that just appeared, or that something above it makes room for, has its place
    // only once that is laid out.
    property Item reached: null

    // Brings all of an item into view, now and where the next frame has it.
    function show(item: Item) {
        root.scrollTo(item)
        root.reached = item
    }

    // Scrolls no further than it takes, and not at all where everything has room.
    function scrollTo(item: Item) {
        const view = root.contentItem as Flickable
        // The layouts around one that just came up have not made room for it yet.
        const around = []
        for (let at = item.parent; at && at !== view.contentItem; at = at.parent)
            around.unshift(at)
        around.forEach(layout => layout.ensurePolished())
        if (view.contentHeight <= view.height) {
            view.contentY = 0
            return
        }
        const top = item.mapToItem(view.contentItem, 0, 0).y - root.slack
        const bottom = top + item.height + 2 * root.slack
        view.contentY = Math.max(0, Math.min(top, Math.max(view.contentY, bottom - view.height)))
    }

    contentWidth: availableWidth
    // By itself the view leaves out how far down the content begins, which is also how much room there is below it.
    contentHeight: root.contentChildren.length > 0 ? root.contentChildren[0].implicitHeight + 2 * root.contentChildren[0].y : 0

    Connections {
        target: root.Window.window
        function onActiveFocusItemChanged() {
            const focused = root.Window.activeFocusItem
            root.reached = null
            for (let item = focused; item !== null; item = item.parent) {
                if (item === root.contentItem) {
                    root.show(focused)
                    return
                }
            }
        }
        // Follows the layout of a frame.
        function onAfterAnimating() {
            if (root.reached !== null)
                root.scrollTo(root.reached)
            root.reached = null
        }
    }
}
