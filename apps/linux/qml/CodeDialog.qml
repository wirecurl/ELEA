import QtQuick
import QtQuick.Controls.Basic
import Elea

// What a QR code says. Whoever made the code chose it, so it is shown in full before anything is opened.
AppDialog {
    id: root

    property alias code: reading.code
    property bool copied: false

    title: qsTr("QR code")
    acceptText: reading.leads ? qsTr("Open page") : qsTr("Done")
    rejectText: qsTr("Close")
    cancellable: reading.leads
    onAboutToShow: {
        root.copied = false
        // So that Return does not open what nobody has read.
        copy.forceActiveFocus()
    }
    onAccepted: reading.open()

    CodeText {
        id: reading
        document: words.textDocument
        strong: Theme.text
        mark: Theme.controlPressed
    }

    contentItem: Column {
        spacing: 16

        Paragraph {
            width: 440
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: reading.leads ? qsTr("Leads to %1").arg(reading.host) : qsTr("It holds this text:")
        }
        Rectangle {
            width: parent.width
            height: Math.max(copy.height + 8, Math.min(words.implicitHeight, 260))
            radius: 12
            color: Theme.control

            ScrollView {
                id: scroll
                anchors.fill: parent
                anchors.rightMargin: copy.width + 8
                contentWidth: availableWidth
                clip: true

                TextArea {
                    id: words
                    objectName: "codeText"
                    leftPadding: 14
                    rightPadding: 8
                    topPadding: 14
                    bottomPadding: 14
                    readOnly: true
                    selectByMouse: true
                    textFormat: TextEdit.PlainText
                    wrapMode: TextEdit.WrapAnywhere
                    text: reading.shown
                    color: reading.leads ? Theme.secondaryText : Theme.text
                    selectionColor: Theme.accent
                    selectedTextColor: Theme.text
                    ContextMenu.menu: TextMenu { editor: words }
                    font.pixelSize: 14
                    background: null
                    Accessible.name: root.title
                }
            }
            IconButton {
                id: copy
                objectName: "copyCode"
                anchors.right: parent.right
                anchors.rightMargin: 4
                y: 4
                iconName: root.copied ? "check" : "copy"
                tip: root.copied ? qsTr("Copied") : qsTr("Copy")
                onClicked: {
                    reading.copy()
                    root.copied = true
                }
            }
        }
        Paragraph {
            visible: reading.foreign
            text: qsTr("This address has letters of other alphabets, which can look like familiar ones.")
        }
    }
}
