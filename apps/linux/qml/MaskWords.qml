pragma Singleton
import QtQml
import Elea

// What is in the way of masks, in words.
QtObject {
    readonly property string skySearched: qsTr("Looking for the sky …")
    readonly property string noSky: qsTr("No sky was found in this photo. If that is wrong, you can paint over it with the brush instead.")

    // Why there can be no more; empty when there can.
    function full(tool: MaskTool, full: int): string {
        switch (full) {
        case MaskTool.Full.Masks:
            return qsTr("A photo has at most %n masks.", "", tool.most)
        case MaskTool.Full.Parts:
            return qsTr("A mask has at most %n shapes.", "", tool.mostOfMask)
        case MaskTool.Full.Shapes:
            return qsTr("The masks of a photo have at most %n shapes together.", "", tool.mostShapes)
        case MaskTool.Full.Subjects:
            return qsTr("The masks of a photo can be of two selections of subject, sky and persons at most. Delete one of these masks first.")
        case MaskTool.Full.OtherSubject:
            return qsTr("A mask is of only one of these: the subject, the sky or one person. Add a mask of its own for this.")
        default:
            return ""
        }
    }

    // Why the server found no sky.
    function sky(problem: int): string {
        switch (problem) {
        case Library.Problem.SubjectsDisabled:
            return qsTr("Finding the sky is turned off on this server.")
        case Library.Problem.SubjectsNotReady:
            return qsTr("The models that find the sky are not on the server yet. Try again later.")
        case Library.Problem.TooManySubjects:
            return qsTr("Too many photos are waiting to have their sky found. Try again in a moment.")
        case Library.Problem.ServerMemoryLow:
            return qsTr("The server has too little free memory to find the sky right now. Try again later.")
        case Library.Problem.SubjectFailed:
            return qsTr("The sky of the photo could not be looked for. Try again.")
        default:
            return Library.describeLive(problem)
        }
    }

    // And why it told nobody in a photo apart.
    function persons(problem: int): string {
        switch (problem) {
        case Library.Problem.SubjectsDisabled:
            return qsTr("Telling persons apart is turned off on this server.")
        case Library.Problem.SubjectsNotReady:
            return qsTr("The models that tell persons apart are not on the server yet. Try again later.")
        case Library.Problem.TooManySubjects:
            return qsTr("Too many photos are waiting to have their persons told apart. Try again in a moment.")
        case Library.Problem.ServerMemoryLow:
            return qsTr("The server has too little free memory to tell persons apart right now. Try again later.")
        case Library.Problem.SubjectFailed:
            return qsTr("The persons in the photo could not be looked for. Try again.")
        default:
            return Library.describeLive(problem)
        }
    }
}
