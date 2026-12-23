#version 450
layout(location = 0) in vec2 vUv;
layout(binding = 0) uniform sampler2D uTex;
layout(location = 0) out vec4 fColor;
void main() {
    fColor = textureLod(uTex, vUv, 0.0);
}
