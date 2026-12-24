pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Copies light and colour from a photo to others, or says why not. Read only when it opens, as MoveMenu.
AppMenu {
    id: root

    required property ColourActions actions
    // Gives the photos it is for.
    required property var photos
    property string copyRefusal
    property string pasteRefusal

    signal copyChosen()
    signal pasteChosen()

    component Refusal: Label {
        visible: text !== ""
        height: visible ? implicitHeight : 0
        width: root.availableWidth
        leftPadding: 42
        rightPadding: 12
        bottomPadding: 8
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 12
    }

    title: qsTr("Light and colour")
    iconName: "sun"
    width: 314
    onAboutToShow: {
        const found = root.photos()
        root.copyRefusal = root.actions.copyRefusal(found)
        root.pasteRefusal = root.actions.pasteRefusal(found)
    }

    AppMenuItem {
        objectName: "copyColourItem"
        enabled: root.copyRefusal === ""
        iconName: "copy"
        text: qsTr("Copy light and colour")
        hint: root.actions.copyKey
        onTriggered: root.copyChosen()
    }
    Refusal {
        objectName: "copyRefusal"
        // Once is enough where neither works for the same reason.
        text: root.copyRefusal !== root.pasteRefusal ? root.copyRefusal : ""
    }
    AppMenuItem {
        objectName: "pasteColourItem"
        enabled: root.pasteRefusal === ""
        iconName: "paste"
        text: qsTr("Paste light and colour")
        hint: root.actions.pasteKey
        onTriggered: root.pasteChosen()
    }
    Refusal {
        objectName: "pasteRefusal"
        text: root.pasteRefusal
    }
}
