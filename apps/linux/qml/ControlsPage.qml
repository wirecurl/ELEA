import QtQuick
import QtQuick.Controls.Basic

// Scrolls controls that are higher than there is room for, so that whatever the keys reach is in view.
ScrollView {
    id: root

    // What the content may reach over its edges by; the view cuts off the rest.
    readonly property real slack: 8
    // What to show with the next frame, as what got the focus. One that just appeared has its place only once that is
    // laid out.
    property Item reached: null

    // Scrolls no further than it takes to see all of an item, and not at all where everything has room.
    function show(item: Item) {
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

    Connections {
        target: root.Window.window
        function onActiveFocusItemChanged() {
            const focused = root.Window.activeFocusItem
            root.reached = null
            for (let item = focused; item !== null; item = item.parent) {
                if (item === root.contentItem) {
                    root.show(focused)
                    root.reached = focused
                    return
                }
            }
        }
        // Follows the layout of a frame.
        function onAfterAnimating() {
            if (root.reached !== null)
                root.show(root.reached)
            root.reached = null
        }
    }
}
