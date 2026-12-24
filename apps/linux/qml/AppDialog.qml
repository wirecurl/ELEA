import QtQuick
import QtQuick.Controls.Basic
import Elea

// The frame of the app's dialogs: a title, what the dialog holds, and Cancel beside the button that accepts.
Dialog {
    id: root

    property string acceptText
    property string rejectText: qsTr("Cancel")
    property bool acceptable: true
    // Without it there is nothing to cancel, as what the dialog changes holds at once.
    property bool cancellable: true
    // For what cannot be taken back.
    property bool destructive: false
    // The button only asks for it, with applied(); the dialog stays open until it is done.
    property bool waits: false
    // Something was asked for and is on its way, which closing the dialog would not stop.
    property bool busy: false

    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    focus: true
    closePolicy: root.busy ? Popup.NoAutoClose : Popup.CloseOnEscape
    padding: 24
    topPadding: 14
    bottomPadding: 8

    Overlay.modal: Rectangle {
        color: Qt.rgba(0, 0, 0, 0.45)
    }

    background: Rectangle {
        radius: 18
        color: Theme.surface
        border.width: 1
        border.color: Theme.surfaceBorder
    }

    header: Label {
        leftPadding: 24
        rightPadding: 24
        topPadding: 22
        text: root.title
        color: Theme.text
        font.pixelSize: 18
        font.weight: Font.Bold
    }

    // Inside an item, as the dialog itself would close whenever the box is accepted.
    footer: Item {
        implicitWidth: buttons.implicitWidth
        implicitHeight: buttons.implicitHeight

        DialogButtonBox {
            id: buttons
            width: parent.width
            alignment: Qt.AlignRight
            // Cancel first and the action last, on every desktop.
            buttonLayout: DialogButtonBox.GnomeLayout
            spacing: 8
            leftPadding: 24
            rightPadding: 24
            bottomPadding: 20
            background: null
            onRejected: root.reject()
            onAccepted: root.waits ? root.applied() : root.accept()

            IconButton {
                visible: root.cancellable
                text: root.rejectText
                enabled: !root.busy
                fill: Theme.control
                DialogButtonBox.buttonRole: DialogButtonBox.RejectRole
            }
            IconButton {
                text: root.acceptText
                enabled: root.acceptable
                fill: !root.acceptable ? Theme.control : root.destructive ? Theme.danger : Theme.accent
                hoverFill: Qt.lighter(fill, 1.15)
                DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
            }
        }
    }
}
