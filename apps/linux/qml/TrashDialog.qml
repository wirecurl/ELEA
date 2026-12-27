import QtQuick
import Elea

// Asks before photos go to the trash and says how many, as one tile may stand for a whole stack.
ConfirmDialog {
    id: root

    // Every photo that goes. Untyped: QML has no type for the 64-bit keys, and list<real> drops them.
    property var keys: []
    // Whether some of them go because a tile stands for their stack.
    property bool stacks: false
    // Whether some of them are in the shared library.
    property bool shared: false
    // Whether they are hidden, which they stay.
    property bool concealed: false

    title: qsTr("Move %Ln item(s) to the Trash?", "", keys.length)
    text: {
        const consequence = shared
                          ? qsTr("Items of the shared library disappear for every member. Any member can restore what is in the trash until it is deleted for good.")
                          : qsTr("Items in the trash can be restored until they are deleted for good.")
        return [stacks ? qsTr("Stacks go to the trash with all their photos.") : "", consequence,
                concealed ? qsTr("You go on seeing them here until then.") : ""].filter(part => part !== "").join(" ")
    }
    acceptText: qsTr("Move to Trash")
    destructive: true
}
