// (the port's own, dev) A picture standing in the stage (`card.rs`): its colour times a gain, its alpha times how
// much of the card shows. Params[0]: alpha, gain, the wipe's reach from the left edge (0..1) and its soft edge.

float4 Card(ShapeIn i) {
    // (hidden where the scene stands in front of it: a fighter, a platform; what stands behind it never is)
    if (SceneDepth(i.pos.xy) < i.depth - 2) return 0;
    float4 c = Tex0.Sample(Clamp, i.uv);
    float reach = Params[0].z * (1 + Params[0].w);
    float wipe = Params[0].w > 0 ? saturate((reach - i.uv.x) / Params[0].w) : step(i.uv.x, Params[0].z);
    return float4(c.rgb * Params[0].y, c.a * Params[0].x * wipe);
}
