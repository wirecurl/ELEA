// openapi-typescript builds its output with the TypeScript 5 compiler API, which TypeScript 7 no longer has.
module.exports = {
  hooks: {
    readPackage(pkg) {
      if (pkg.name === 'openapi-typescript') {
        delete pkg.peerDependencies.typescript
        pkg.dependencies.typescript = '5.9.3'
      }
      return pkg
    },
  },
}
