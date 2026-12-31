import Testing

@testable import Elea

struct ServerNameTests {
    @Test(arguments: [
        ("https://photos.example.com/", "photos.example.com"),
        ("photos.example.com", "photos.example.com"),
        ("https://example.com/elea/", "example.com/elea"),
        ("http://192.168.1.5:8470/", "http://192.168.1.5:8470"),
    ])
    func `leaves out what every address has`(address: String, name: String) {
        #expect(serverName(address) == name)
    }
}
