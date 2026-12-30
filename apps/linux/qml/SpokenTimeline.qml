import QtQuick
import Elea

// A timeline that a screen reader takes for a list, called after the tile the arrow keys went to. Each of their steps
// says it.
Timeline {
    id: root

    // What it is called while they were nowhere yet.
    required property string title
    // What the tile at an index shows, in parts; empty ones are left out.
    required property var describe
    readonly property int count: root.assets?.count ?? 0

    // Nothing of it is worked out before a reader listens.
    function called(index: int): string {
        if (index < 0 || index >= root.count)
            return root.title
        const isPicked = (root.selection?.count ?? 0) > 0 && root.selection.contains(root.assets.assetKey(index))
        return [...root.describe(index), isPicked ? qsTr("Selected") : "",
                qsTr("%L1 of %L2").arg(index + 1).arg(root.count)].filter(part => part !== "").join(", ")
    }

    Accessible.role: Accessible.List
    Accessible.name: root.called(root.heardIndex)
    Accessible.focusable: true
    Accessible.focused: root.activeFocus
    onStepped: root.Accessible.announce(root.Accessible.name)
}
