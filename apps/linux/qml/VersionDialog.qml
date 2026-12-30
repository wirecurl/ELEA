import QtQuick
import Elea

// Asks for the name of a version, and says what comes of the one that is entered.
NameDialog {
    id: root

    required property PhotoVersions versions
    // Whether the version called `name` gets it, instead of a state without one.
    property bool renaming: false

    // Longer ones are told of instead of cut off.
    longest: 1000
    problem: !root.visible ? "" : root.renaming ? root.versions.problemOf(root.entered, root.name) : root.versions.problemOf(root.entered)
    outcome: root.visible && !root.renaming ? root.versions.moved(root.entered) : ""
}
