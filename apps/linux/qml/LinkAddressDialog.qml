import QtQuick
import QtQuick.Controls.Basic
import Elea

// Shows the address of a new link, the only time anybody can see it.
AppDialog {
    id: root

    required property AlbumLinks links
    property bool copied: false

    title: qsTr("Link created")
    acceptText: qsTr("Done")
    cancellable: false
    onAboutToShow: {
        root.copied = false
        copy.forceActiveFocus()
    }
    onClosed: root.links.forgetAddress()

    contentItem: Column {
        spacing: 16

        Paragraph {
            width: 440
            text: qsTr("This link is shown only now. Copy it and send it on. Later you can revoke it, but not see it again.")
        }
        Rectangle {
            width: parent.width
            height: Math.max(copy.height + 8, address.implicitHeight + 24)
            radius: 12
            color: Theme.control

            // Not to be selected: copied by hand it would stay in what a clipboard manager keeps.
            Label {
                id: address
                objectName: "address"
                x: 14
                anchors.verticalCenter: parent.verticalCenter
                width: copy.x - 22
                text: root.links.address
                textFormat: Text.PlainText
                wrapMode: Text.WrapAnywhere
                color: Theme.text
                font.pixelSize: 14
            }
            IconButton {
                id: copy
                anchors.right: parent.right
                anchors.rightMargin: 4
                anchors.verticalCenter: parent.verticalCenter
                iconName: root.copied ? "check" : "copy"
                tip: root.copied ? qsTr("Copied") : qsTr("Copy link")
                onClicked: {
                    root.links.copyAddress()
                    root.copied = true
                }
            }
        }
    }
}
