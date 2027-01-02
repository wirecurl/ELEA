import EleaEngine
import Foundation

extension Problem {
    /// What went wrong and what to do about it.
    var message: String {
        switch self {
        case .AddressEmpty: String(localized: .addressEmpty)
        case .AddressMalformed: String(localized: .addressMalformed)
        case .AddressScheme: String(localized: .addressScheme)
        case .AddressPlainHttp: String(localized: .addressPlainHttp)
        case .AddressCredentials: String(localized: .addressCredentials)
        case .AddressQuery: String(localized: .addressQuery)
        case .Unreachable, .UnreachableNearby: String(localized: .problemUnreachable)
        case .Tls: String(localized: .problemTls)
        case .NotElea: String(localized: .problemNotElea(Product.name))
        case .NeedsSetup: String(localized: .problemNeedsSetup)
        case .WrongCredentials: String(localized: .problemWrongCredentials)
        case .TooManyAttempts: String(localized: .problemTooManyAttempts)
        case .Cancelled: String(localized: .problemCancelled)
        case .TimedOut: String(localized: .problemTimedOut)
        case .Expired: String(localized: .problemExpired)
        case .NotStored: String(localized: .problemNotStored)
        case .SearchDisabled: String(localized: .searchDisabledTitle)
        case .SearchNotReady: String(localized: .searchNotReadyTitle)
        case .SearchUnavailable: String(localized: .searchUnavailableTitle)
        case .PersonGone: String(localized: .refusedPersonGone)
        case .FacesGone: String(localized: .refusedFaceGone)
        case .PictureChanged: String(localized: .refusedPictureChanged)
        case .PlaceTaken: String(localized: .refusedPlaceTaken)
        case .TooManyFaces: String(localized: .refusedTooManyFaces)
        case .InTrash: String(localized: .refusedTrashed)
        case .LaterEdit: String(localized: .refusedLaterEdit)
        case .TooManyPresets: String(localized: .refusedTooManyPresets)
        case .Failed: String(localized: .problemOther)
        }
    }
}
