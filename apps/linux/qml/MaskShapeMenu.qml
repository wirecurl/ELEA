pragma ComponentBehavior: Bound
import QtQuick
import Elea

// The kinds of a further shape that joins those of the chosen mask in one way.
AppMenu {
    id: root

    required property MaskTool tool
    required property int joining
    // As MaskControls has them.
    required property var kinds
    // The object names of its rows begin with it.
    required property string prefix

    component KindItem: AppMenuItem {
        id: item

        required property int place
        readonly property var kind: root.kinds[item.place]

        objectName: root.prefix + item.kind.name
        enabled: root.tool.shapesFull === MaskTool.Full.Nothing
        iconName: item.kind.icon
        text: item.kind.label
        onTriggered: {
            if (item.kind.value === MaskTool.Kind.Brush)
                root.tool.beginShape(root.joining)
            else
                root.tool.addShape(item.kind.value, root.joining)
        }
    }

    KindItem { place: 0 }
    KindItem { place: 1 }
    KindItem { place: 2 }
}
