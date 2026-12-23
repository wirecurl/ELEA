import QtQuick

// Another look at a photo, such as its original: a tap switches to it and the next one back, holding shows it for as
// long as it is held.
QtObject {
    id: root

    property bool on: false
    // Whatever is said meanwhile is there to be read, however short the press was.
    property bool fixed: false
    // How long a press lasts to count as holding rather than as a tap, in milliseconds.
    readonly property int holdTime: 350
    // When the press that switched it on began; 0 for none.
    property real since: 0

    function press() {
        if (root.fixed)
            return
        root.since = root.on ? 0 : Date.now()
        root.on = !root.on
    }

    function release() {
        if (!root.fixed && root.since > 0 && Date.now() - root.since >= root.holdTime)
            root.on = false
        root.since = 0
    }

    function end() {
        root.since = 0
        root.on = false
    }
}
