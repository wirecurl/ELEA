pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// A choice from a list in the look of the app. The list drops down as a menu does.
ComboBox {
    id: root

    readonly property real room: Window.height

    padding: 10
    topPadding: 0
    bottomPadding: 0
    font.pixelSize: 14

    contentItem: AppLabel {
        verticalAlignment: Text.AlignVCenter
        text: root.displayText
        font: root.font
        color: root.enabled ? Theme.text : Theme.tertiaryText
        elide: Text.ElideRight
    }
    indicator: Image {
        x: root.width - width - root.padding
        y: (root.height - height) / 2
        source: Theme.icon("next")
        sourceSize: Qt.size(16, 16)
        rotation: 90
        opacity: root.enabled ? 1 : 0.35
    }
    background: FieldGround {
        hovered: root.hovered
        pressed: root.down
        focused: root.visualFocus
    }

    delegate: ChoiceRow {
        required property var model
        required property int index

        width: ListView.view.width
        text: model[root.textRole]
        chosen: root.currentIndex === index
        highlighted: root.highlightedIndex === index
        hoverEnabled: root.hoverEnabled
    }

    popup: Popup {
        y: root.height + 4
        width: root.width
        height: Math.min(contentItem.implicitHeight + topPadding + bottomPadding, root.room - topMargin - bottomMargin)
        margins: 8
        padding: 6

        enter: Transition {
            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.fast }
        }
        exit: Transition {
            NumberAnimation { property: "opacity"; from: 1; to: 0; duration: 120 }
        }
        contentItem: ListView {
            clip: true
            implicitHeight: contentHeight
            model: root.delegateModel
            currentIndex: root.highlightedIndex
            highlightMoveDuration: 0
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}
        }
        background: RaisedPanel {}
    }
}
