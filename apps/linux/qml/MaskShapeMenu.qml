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
    // Whether a shape can be of the subject, of the sky and of a person, and why it still cannot; empty when it can.
    required property bool finds
    required property bool findsSky
    required property bool findsPersons
    required property string subjectProblem
    required property string skyProblem
    required property string personProblem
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
    KindItem {
        place: 3
        visible: root.finds
        enabled: root.tool.subjectShapesFull === MaskTool.Full.Nothing
    }
    // Taken from a mask or cut out of it, all around the subject is what the subject is the other way.
    KindItem {
        place: 4
        visible: root.finds && root.joining === MaskTool.Joining.Add
        enabled: root.tool.subjectShapesFull === MaskTool.Full.Nothing
    }
    MenuNote {
        objectName: root.prefix + "SubjectProblem"
        width: root.availableWidth
        leftPadding: 42
        text: root.subjectProblem
    }
    KindItem {
        place: 5
        visible: root.findsSky
        enabled: root.tool.skyShapesFull === MaskTool.Full.Nothing
    }
    KindItem {
        place: 6
        visible: root.findsSky && root.joining === MaskTool.Joining.Add
        enabled: root.tool.skyShapesFull === MaskTool.Full.Nothing
    }
    MenuNote {
        objectName: root.prefix + "SkyProblem"
        width: root.availableWidth
        leftPadding: 42
        text: root.skyProblem
    }
    KindItem {
        place: 7
        visible: root.findsPersons
        enabled: root.tool.personShapesFull === MaskTool.Full.Nothing
    }
    KindItem {
        place: 8
        visible: root.findsPersons && root.joining === MaskTool.Joining.Add
        enabled: root.tool.personShapesFull === MaskTool.Full.Nothing
    }
    MenuNote {
        objectName: root.prefix + "PersonProblem"
        width: root.availableWidth
        leftPadding: 42
        text: root.personProblem
    }
}
