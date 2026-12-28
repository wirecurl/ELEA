pragma ComponentBehavior: Bound
import QtQuick
import Elea

// The digits: 1 to 5 give photos so many stars, 0 takes them away.
Item {
    id: root

    property bool active: false
    // Why what they would be for can have none, which they say instead; else empty.
    property string blocked: ""
    // Tells the photos they are for. Untyped, as QML has no type for the 64-bit keys.
    required property var keys

    signal told(string text)
    // How many got which stars, and what Library.undoLabels takes to take it back.
    signal relabelled(int count, string stars, string undo)

    function give(stars: int) {
        if (root.blocked !== "") {
            root.told(root.blocked)
            return
        }
        const done = Library.giveStars(root.keys(), stars)
        if (done === undefined)
            return
        if (done.count > 0)
            root.relabelled(done.count, stars > 0 ? qsTr("%Ln star(s)", "", stars) : qsTr("Without stars"), done.undo)
        // Without a star before, there is nothing to say of taking them away.
        else if (stars > 0)
            root.told(qsTr("It was like that everywhere already."))
    }

    Instantiator {
        model: 6
        delegate: Shortcut {
            required property int index
            sequence: String(index)
            autoRepeat: false
            enabled: root.active
            onActivated: root.give(index)
        }
    }
}
