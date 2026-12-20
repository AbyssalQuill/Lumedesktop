struct VertexOutput { float4 position : SV_POSITION; float2 uv : TEXCOORD0; };
VertexOutput main(uint id : SV_VertexID) {
  VertexOutput output;
  float2 p = float2((id << 1) & 2, id & 2);
  output.uv = p;
  output.position = float4(p * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
  return output;
}
