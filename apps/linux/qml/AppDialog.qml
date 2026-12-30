import QtQuick
import QtQuick.Controls.Basic
import Elea

// The frame of the app's dialogs: a title, what the dialog holds, and Cancel beside the button that accepts.
Dialog {
    id: root

    property string acceptText
    property string rejectText: qsTr("Cancel")
    // A third answer between the two, told by otherwise().
    property string otherText
    property bool acceptable: true
    // Without it there is nothing to cancel, as what the dialog changes holds at once.
    property bool cancellable: true
    // For what cannot be taken back.
    property bool destructive: false
    // The button only asks for it, with applied(); the dialog stays open until it is done.
    property bool waits: false
    // Something was asked for and is on its way, which closing the dialog would not stop.
    property bool busy: false
    // Whether accepting is the main step, and not something the dialog holds.
    property bool leads: true
    // Icons at the right end of the title.
    property alias tools: tools.data

    signal otherwise()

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

    header: Item {
        implicitWidth: titleLabel.implicitWidth + (tools.width > 0 ? tools.width + 14 : 0) + 48
        implicitHeight: 22 + titleLabel.implicitHeight

        AppLabel {
            id: titleLabel
            anchors.left: parent.left
            anchors.leftMargin: 24
            anchors.right: tools.left
            anchors.rightMargin: tools.width > 0 ? 14 : 0
            y: 22
            text: root.title
            elide: Text.ElideRight
            color: Theme.text
            font.pixelSize: 18
            font.weight: Font.Bold
        }
        Row {
            id: tools
            anchors.right: parent.right
            // With the icon, not its ground, in line with what is below.
            anchors.rightMargin: width > 0 ? 14 : 24
            anchors.verticalCenter: titleLabel.verticalCenter
        }
    }

    // Inside an item, as the dialog itself would close whenever the box is accepted.
    footer: Item {
        implicitWidth: shownButtons.implicitWidth + buttons.leftPadding + buttons.rightPadding
        implicitHeight: buttons.implicitHeight

        DialogButtonBox {
            id: buttons
            width: parent.width
            alignment: Qt.AlignRight
            // Cancel first and the action last, on every desktop.
            buttonLayout: DialogButtonBox.AndroidLayout
            spacing: 8
            leftPadding: 24
            rightPadding: 24
            bottomPadding: 20
            background: null
            // The box gives hidden buttons their room; a row does not.
            contentWidth: shownButtons.implicitWidth
            contentItem: Row {
                id: shownButtons
                spacing: buttons.spacing

                Repeater {
                    model: buttons.contentModel
                }
            }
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
                objectName: "otherAnswer"
                visible: root.otherText !== ""
                text: root.otherText
                enabled: !root.busy
                fill: Theme.control
                // Only for its place.
                DialogButtonBox.buttonRole: DialogButtonBox.DestructiveRole
                onClicked: root.otherwise()
            }
            IconButton {
                text: root.acceptText
                enabled: root.acceptable
                fill: !root.acceptable || !root.leads ? Theme.control : root.destructive ? Theme.danger : Theme.accent
                hoverFill: root.leads ? Qt.lighter(fill, 1.15) : Theme.controlHover
                DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
            }
        }
    }
}
