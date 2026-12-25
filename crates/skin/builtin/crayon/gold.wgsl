// A patch of yellow under some words, from gold.webp. Static.
fn effect(i: EffectInput) -> vec4<f32> {
    return sample0(i.uv);
}
