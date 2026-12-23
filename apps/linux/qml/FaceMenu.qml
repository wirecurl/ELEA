import QtQuick
import Elea

// What can be done about a face in a photo, the same on the photo and in the info panel.
AppMenu {
    id: root

    required property PersonActions actions
    // Of the shared library.
    property bool shared: false
    // Off in the trash, where a photo can only be looked at.
    property bool canChange: true
    // As in AssetInfo.faces; null for none.
    property var face: null
    readonly property bool named: (root.face?.name ?? "") !== ""
    readonly property bool suggested: (root.face?.suggested ?? "") !== ""
    readonly property bool grouped: (root.face?.person ?? "") !== ""
    readonly property bool drawn: root.face?.drawn ?? false

    signal personRequested(string id, string name)
    signal moveRequested(var face)

    // Opens below `button`, from its left end or up to its right one.
    function show(face: var, button: Item, toTheLeft: bool) {
        root.face = face
        root.popup(button, toTheLeft ? button.width - root.width : 0, button.height + 4)
    }

    width: 280

    AppMenuItem {
        visible: root.canChange && root.suggested
        text: qsTr("Yes, %1").arg(root.face?.suggestedName ?? "")
        onTriggered: root.actions.confirmFace(root.face)
    }
    AppMenuItem {
        visible: root.canChange && root.suggested
        text: qsTr("Not %1").arg(root.face?.suggestedName ?? "")
        onTriggered: root.actions.rejectFace(root.face, root.face.suggested, root.face.suggestedName)
    }
    AppMenuItem {
        visible: root.grouped
        text: root.named ? qsTr("Show photos of %1").arg(root.face.name) : qsTr("Show photos of this person")
        onTriggered: root.personRequested(root.face.person, root.named ? root.face.name : qsTr("Unnamed"))
    }
    AppMenuItem {
        visible: root.canChange
        text: root.named || root.suggested ? qsTr("Somebody else…") : qsTr("Add name…")
        onTriggered: root.actions.askFace(root.face, root.shared)
    }
    AppMenuItem {
        visible: root.canChange && root.grouped
        text: root.named ? qsTr("Not %1").arg(root.face.name) : qsTr("Not this person")
        onTriggered: root.actions.rejectFace(root.face, root.face.person, root.face.name)
    }
    AppMenuItem {
        visible: root.canChange && root.grouped
        text: qsTr("Use as cover photo")
        onTriggered: root.actions.setCover(root.face.person, root.face.id)
    }
    AppMenuSeparator {}
    AppMenuItem {
        visible: root.canChange && root.drawn && !(root.face?.cutAway ?? true)
        text: qsTr("Move frame…")
        onTriggered: root.moveRequested(root.face)
    }
    AppMenuItem {
        visible: root.canChange
        text: root.drawn ? qsTr("Remove frame") : qsTr("This is not a face")
        onTriggered: root.actions.dismissFace(root.face)
    }
}
