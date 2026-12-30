import QtQuick
import QtQuick.Controls.Basic
import Elea

// What the shell needs to know about the page on top of its stack.
FocusScope {
    required property string title
    // A photo fills the window; the shell's chrome steps aside.
    property bool viewing: false
    // Photos are being picked for an action; the dock steps aside for the page's actions.
    property bool picking: false
    property color ground: Theme.plainGround
    // The timeline the dock zooms, if the page has one.
    property Timeline timeline: null
    // Room the shell's controls take at the right end of the header; the bell shows for members of a shared library.
    readonly property real accountSpace: Theme.accountSpace + (Library.backend === Library.Backend.Elea ? Theme.noticesSpace : 0)
    // Only the page on top takes keys; one below keeps its state, such as an open photo, and the
    // same shortcut in two pages would fire in neither.
    readonly property bool current: StackView.status === StackView.Active

    // Opens a part of the library as a timeline.
    signal opened(int scope, string id, string title)
    // To where the user decides about what guests sent.
    signal guestsRequested()
    // Something was decided about people; undo is what People.undo takes, empty when nothing takes it back.
    signal told(string text, string undo)
    // Photos were turned, cropped or shown as they were; undo is what Library.undoEdits takes.
    signal edited(string text, string undo)
    // The same for Library.undoTrim().
    signal trimmed(string text, string undo)
    // It was corrected what photos were recognised as; undo is what Library.undoContents takes.
    signal recognised(string text, string undo)
    // The stars and keywords of photos were changed, to which stars where it is about them alone, and what
    // Library.undoLabels takes.
    signal relabelled(string text, string details, string undo)
    // The time or place of photos was corrected, what went wrong with the rest, and what Corrections.undo takes.
    signal corrected(string text, string details, string undo)

    // Steps back within the page, such as out of a photo; false if there is nothing to step out of.
    function stepBack(): bool {
        return false
    }
}
