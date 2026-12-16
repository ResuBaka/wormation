variable "IMAGE_PREFIX" {
  default = "wormation"
}
variable "IMAGE_TAG" {
  default = "ci"
}
variable "IMAGE_SOURCE" {
  default = ""
}
variable "WORMATION_BUILD_COMMIT" {
  default = ""
}
variable "IMAGE_CACHE" {
  default = "off"
}

group "default" {
  targets = ["server", "worker", "admin-ui"]
}

target "_image" {
  context = "."
  labels = {
    "org.opencontainers.image.source"   = IMAGE_SOURCE
    "org.opencontainers.image.revision" = WORMATION_BUILD_COMMIT
    "org.opencontainers.image.version"  = IMAGE_TAG
    "org.opencontainers.image.licenses" = "MIT"
  }
}

target "_rust" {
  inherits = ["_image"]
  dockerfile = "docker/Dockerfile"
  args = {
    WORMATION_BUILD_COMMIT = WORMATION_BUILD_COMMIT
  }
  cache-from = IMAGE_CACHE == "off" ? [] : ["type=gha,scope=wormation-rust"]
}

target "server" {
  inherits = ["_rust"]
  target = "server"
  tags = ["${IMAGE_PREFIX}-server:${IMAGE_TAG}"]
  # Both targets share the compiler stages. Only one may write this scope.
  cache-to = IMAGE_CACHE == "write" ? ["type=gha,scope=wormation-rust,mode=max,ignore-error=true"] : []
}

target "worker" {
  inherits = ["_rust"]
  target = "worker"
  tags = ["${IMAGE_PREFIX}-worker:${IMAGE_TAG}"]
}

target "admin-ui" {
  inherits = ["_image"]
  dockerfile = "docker/Dockerfile"
  target = "admin-ui"
  tags = ["${IMAGE_PREFIX}-admin-ui:${IMAGE_TAG}"]
  cache-from = IMAGE_CACHE == "off" ? [] : ["type=gha,scope=wormation-ui"]
  cache-to = IMAGE_CACHE == "write" ? ["type=gha,scope=wormation-ui,mode=max,ignore-error=true"] : []
}
