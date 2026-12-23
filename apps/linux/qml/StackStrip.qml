pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The photos of a stack as small pictures to step through, with a way to show the stack as another of them.
Frost {
    id: root

    required property StackAssets stack
    // Index of the photo shown; -1 outside a stack.
    property int current: -1
    property real maximumWidth: 600
    property bool canChange: false
    property string keyHint

    signal chosen(int index)
    signal keyPhotoChosen()

    width: Math.min(root.maximumWidth, photos.contentWidth + pinButton.width + row.spacing + 16)
    height: 64
    radius: 18

    Row {
        id: row
        x: 8
        anchors.verticalCenter: parent.verticalCenter
        spacing: 6

        ListView {
            id: photos
            width: root.width - pinButton.width - row.spacing - 16
            height: 48
            orientation: ListView.Horizontal
            spacing: 4
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: root.stack.keys
            onModelChanged: Qt.callLater(photos.follow)
            onWidthChanged: Qt.callLater(photos.follow)

            function follow() {
                if (root.current >= 0)
                    photos.positionViewAtIndex(root.current, ListView.Contain)
            }

            delegate: AbstractButton {
                id: photo
                required property var modelData
                required property int index
                readonly property bool shown: photo.index === root.current
                readonly property bool isKey: photo.index === root.stack.keyPhoto

                width: 48
                height: 48
                hoverEnabled: true
                focusPolicy: Qt.NoFocus
                Accessible.name: {
                    const position = qsTr("%L1 of %L2").arg(photo.index + 1).arg(photos.count)
                    return photo.isKey ? position + ", " + qsTr("Key Photo") : position
                }
                Accessible.checkable: true
                Accessible.checked: photo.shown
                ToolTip.text: qsTr("Key Photo")
                ToolTip.visible: photo.isKey && photo.hovered
                ToolTip.delay: 700
                onClicked: root.chosen(photo.index)

                contentItem: Item {
                    RoundedImage {
                        anchors.fill: parent
                        radius: 10
                        placeholder: root.stack.averageColor(photo.index)
                        // A reload is when the count changes, so reading it ties the picture to one.
                        source: root.stack.count > 0 ? Library.imageSource(photo.modelData, "small") : ""
                        sourceSize: Qt.size(96, 96)
                        opacity: photo.shown || photo.hovered ? 1 : 0.6
                        Behavior on opacity { NumberAnimation { duration: Theme.fast } }
                    }
                    Rectangle {
                        anchors.fill: parent
                        visible: photo.shown
                        radius: 10
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.accent
                    }
                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 5
                        visible: photo.isKey
                        width: 8
                        height: 8
                        radius: 4
                        color: Theme.text
                        border.width: 1
                        border.color: Qt.rgba(0, 0, 0, 0.4)
                    }
                }
            }
        }

        IconButton {
            id: pinButton
            objectName: "makeKeyPhoto"
            height: 44
            anchors.verticalCenter: parent.verticalCenter
            // It keeps its place on the key photo, so the pictures do not move under the pointer.
            enabled: root.canChange && root.current >= 0 && root.current !== root.stack.keyPhoto
            iconName: "pin"
            tip: qsTr("Make Key Photo (%1)").arg(root.keyHint)
            onClicked: root.keyPhotoChosen()
        }
    }

    onCurrentChanged: photos.follow()
}
