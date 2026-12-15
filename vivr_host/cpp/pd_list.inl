// Scoped forwarding adapter for UEVR beta 6. The DLL uses whole-resource
// copies between its W x H and (W+1) x (H+1) scratch surfaces. D3D12
// requires identical sizes for CopyResource, so copy the shared rect.
// Only the synchronous EvaluateFrameWarp call receives this object.
struct WarpList final : List
{
    List *target;
    explicit WarpList(List *list) : target(list)
    {
    }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void **p) override
    {
        if (!p)
            return E_POINTER;
        if (id == __uuidof(IUnknown) || id == __uuidof(ID3D12Object) || id == __uuidof(ID3D12DeviceChild) ||
            id == __uuidof(ID3D12CommandList) || id == __uuidof(List))
        {
            *p = static_cast<List *>(this);
            AddRef();
            return S_OK;
        }
        return target->QueryInterface(id, p);
    }
    ULONG STDMETHODCALLTYPE AddRef() override
    {
        return target->AddRef();
    }
    ULONG STDMETHODCALLTYPE Release() override
    {
        return target->Release();
    }
    HRESULT STDMETHODCALLTYPE GetPrivateData(REFGUID g, UINT *n, void *p) override
    {
        return target->GetPrivateData(g, n, p);
    }
    HRESULT STDMETHODCALLTYPE SetPrivateData(REFGUID g, UINT n, const void *p) override
    {
        return target->SetPrivateData(g, n, p);
    }
    HRESULT STDMETHODCALLTYPE SetPrivateDataInterface(REFGUID g, const IUnknown *p) override
    {
        return target->SetPrivateDataInterface(g, p);
    }
    HRESULT STDMETHODCALLTYPE SetName(LPCWSTR name) override
    {
        return target->SetName(name);
    }
    HRESULT STDMETHODCALLTYPE GetDevice(REFIID id, void **p) override
    {
        return target->GetDevice(id, p);
    }
    D3D12_COMMAND_LIST_TYPE STDMETHODCALLTYPE GetType() override
    {
        return target->GetType();
    }
    void STDMETHODCALLTYPE CopyResource(Resource *dst, Resource *src) override
    {
        auto a = dst->GetDesc(), b = src->GetDesc();
        if (a.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D && a.Dimension == b.Dimension && a.MipLevels == 1 &&
            b.MipLevels == 1 && a.DepthOrArraySize == 1 && b.DepthOrArraySize == 1 && a.SampleDesc.Count == 1 &&
            b.SampleDesc.Count == 1 &&
            ((a.Width == b.Width + 1 && a.Height == b.Height + 1) ||
             (b.Width == a.Width + 1 && b.Height == a.Height + 1)))
        {
            D3D12_TEXTURE_COPY_LOCATION to{dst}, from{src};
            D3D12_BOX box{0, 0, 0, UINT(std::min(a.Width, b.Width)), std::min(a.Height, b.Height), 1};
            target->CopyTextureRegion(&to, 0, 0, 0, &from, &box);
            return;
        }
        target->CopyResource(dst, src);
    }
    HRESULT STDMETHODCALLTYPE Close(void) override
    {
        return target->Close();
    }
    HRESULT STDMETHODCALLTYPE Reset(ID3D12CommandAllocator *pAllocator, ID3D12PipelineState *pInitialState) override
    {
        return target->Reset(pAllocator, pInitialState);
    }
    void STDMETHODCALLTYPE ClearState(ID3D12PipelineState *pPipelineState) override
    {
        return target->ClearState(pPipelineState);
    }
    void STDMETHODCALLTYPE DrawInstanced(UINT VertexCountPerInstance, UINT InstanceCount, UINT StartVertexLocation,
                                         UINT StartInstanceLocation) override
    {
        return target->DrawInstanced(VertexCountPerInstance, InstanceCount, StartVertexLocation, StartInstanceLocation);
    }
    void STDMETHODCALLTYPE DrawIndexedInstanced(UINT IndexCountPerInstance, UINT InstanceCount, UINT StartIndexLocation,
                                                INT BaseVertexLocation, UINT StartInstanceLocation) override
    {
        return target->DrawIndexedInstanced(IndexCountPerInstance, InstanceCount, StartIndexLocation,
                                            BaseVertexLocation, StartInstanceLocation);
    }
    void STDMETHODCALLTYPE Dispatch(UINT ThreadGroupCountX, UINT ThreadGroupCountY, UINT ThreadGroupCountZ) override
    {
        return target->Dispatch(ThreadGroupCountX, ThreadGroupCountY, ThreadGroupCountZ);
    }
    void STDMETHODCALLTYPE CopyBufferRegion(ID3D12Resource *pDstBuffer, UINT64 DstOffset, ID3D12Resource *pSrcBuffer,
                                            UINT64 SrcOffset, UINT64 NumBytes) override
    {
        return target->CopyBufferRegion(pDstBuffer, DstOffset, pSrcBuffer, SrcOffset, NumBytes);
    }
    void STDMETHODCALLTYPE CopyTextureRegion(const D3D12_TEXTURE_COPY_LOCATION *pDst, UINT DstX, UINT DstY, UINT DstZ,
                                             const D3D12_TEXTURE_COPY_LOCATION *pSrc, const D3D12_BOX *pSrcBox) override
    {
        return target->CopyTextureRegion(pDst, DstX, DstY, DstZ, pSrc, pSrcBox);
    }
    void STDMETHODCALLTYPE CopyTiles(ID3D12Resource *pTiledResource,
                                     const D3D12_TILED_RESOURCE_COORDINATE *pTileRegionStartCoordinate,
                                     const D3D12_TILE_REGION_SIZE *pTileRegionSize, ID3D12Resource *pBuffer,
                                     UINT64 BufferStartOffsetInBytes, D3D12_TILE_COPY_FLAGS Flags) override
    {
        return target->CopyTiles(pTiledResource, pTileRegionStartCoordinate, pTileRegionSize, pBuffer,
                                 BufferStartOffsetInBytes, Flags);
    }
    void STDMETHODCALLTYPE ResolveSubresource(ID3D12Resource *pDstResource, UINT DstSubresource,
                                              ID3D12Resource *pSrcResource, UINT SrcSubresource,
                                              DXGI_FORMAT Format) override
    {
        return target->ResolveSubresource(pDstResource, DstSubresource, pSrcResource, SrcSubresource, Format);
    }
    void STDMETHODCALLTYPE IASetPrimitiveTopology(D3D12_PRIMITIVE_TOPOLOGY PrimitiveTopology) override
    {
        return target->IASetPrimitiveTopology(PrimitiveTopology);
    }
    void STDMETHODCALLTYPE RSSetViewports(UINT NumViewports, const D3D12_VIEWPORT *pViewports) override
    {
        return target->RSSetViewports(NumViewports, pViewports);
    }
    void STDMETHODCALLTYPE RSSetScissorRects(UINT NumRects, const D3D12_RECT *pRects) override
    {
        return target->RSSetScissorRects(NumRects, pRects);
    }
    void STDMETHODCALLTYPE OMSetBlendFactor(const FLOAT BlendFactor[4]) override
    {
        return target->OMSetBlendFactor(BlendFactor);
    }
    void STDMETHODCALLTYPE OMSetStencilRef(UINT StencilRef) override
    {
        return target->OMSetStencilRef(StencilRef);
    }
    void STDMETHODCALLTYPE SetPipelineState(ID3D12PipelineState *pPipelineState) override
    {
        return target->SetPipelineState(pPipelineState);
    }
    void STDMETHODCALLTYPE ResourceBarrier(UINT NumBarriers, const D3D12_RESOURCE_BARRIER *pBarriers) override
    {
        return target->ResourceBarrier(NumBarriers, pBarriers);
    }
    void STDMETHODCALLTYPE ExecuteBundle(ID3D12GraphicsCommandList *pCommandList) override
    {
        return target->ExecuteBundle(pCommandList);
    }
    void STDMETHODCALLTYPE SetDescriptorHeaps(UINT NumDescriptorHeaps,
                                              ID3D12DescriptorHeap *const *ppDescriptorHeaps) override
    {
        return target->SetDescriptorHeaps(NumDescriptorHeaps, ppDescriptorHeaps);
    }
    void STDMETHODCALLTYPE SetComputeRootSignature(ID3D12RootSignature *pRootSignature) override
    {
        return target->SetComputeRootSignature(pRootSignature);
    }
    void STDMETHODCALLTYPE SetGraphicsRootSignature(ID3D12RootSignature *pRootSignature) override
    {
        return target->SetGraphicsRootSignature(pRootSignature);
    }
    void STDMETHODCALLTYPE SetComputeRootDescriptorTable(UINT RootParameterIndex,
                                                         D3D12_GPU_DESCRIPTOR_HANDLE BaseDescriptor) override
    {
        return target->SetComputeRootDescriptorTable(RootParameterIndex, BaseDescriptor);
    }
    void STDMETHODCALLTYPE SetGraphicsRootDescriptorTable(UINT RootParameterIndex,
                                                          D3D12_GPU_DESCRIPTOR_HANDLE BaseDescriptor) override
    {
        return target->SetGraphicsRootDescriptorTable(RootParameterIndex, BaseDescriptor);
    }
    void STDMETHODCALLTYPE SetComputeRoot32BitConstant(UINT RootParameterIndex, UINT SrcData,
                                                       UINT DestOffsetIn32BitValues) override
    {
        return target->SetComputeRoot32BitConstant(RootParameterIndex, SrcData, DestOffsetIn32BitValues);
    }
    void STDMETHODCALLTYPE SetGraphicsRoot32BitConstant(UINT RootParameterIndex, UINT SrcData,
                                                        UINT DestOffsetIn32BitValues) override
    {
        return target->SetGraphicsRoot32BitConstant(RootParameterIndex, SrcData, DestOffsetIn32BitValues);
    }
    void STDMETHODCALLTYPE SetComputeRoot32BitConstants(UINT RootParameterIndex, UINT Num32BitValuesToSet,
                                                        const void *pSrcData, UINT DestOffsetIn32BitValues) override
    {
        return target->SetComputeRoot32BitConstants(RootParameterIndex, Num32BitValuesToSet, pSrcData,
                                                    DestOffsetIn32BitValues);
    }
    void STDMETHODCALLTYPE SetGraphicsRoot32BitConstants(UINT RootParameterIndex, UINT Num32BitValuesToSet,
                                                         const void *pSrcData, UINT DestOffsetIn32BitValues) override
    {
        return target->SetGraphicsRoot32BitConstants(RootParameterIndex, Num32BitValuesToSet, pSrcData,
                                                     DestOffsetIn32BitValues);
    }
    void STDMETHODCALLTYPE SetComputeRootConstantBufferView(UINT RootParameterIndex,
                                                            D3D12_GPU_VIRTUAL_ADDRESS BufferLocation) override
    {
        return target->SetComputeRootConstantBufferView(RootParameterIndex, BufferLocation);
    }
    void STDMETHODCALLTYPE SetGraphicsRootConstantBufferView(UINT RootParameterIndex,
                                                             D3D12_GPU_VIRTUAL_ADDRESS BufferLocation) override
    {
        return target->SetGraphicsRootConstantBufferView(RootParameterIndex, BufferLocation);
    }
    void STDMETHODCALLTYPE SetComputeRootShaderResourceView(UINT RootParameterIndex,
                                                            D3D12_GPU_VIRTUAL_ADDRESS BufferLocation) override
    {
        return target->SetComputeRootShaderResourceView(RootParameterIndex, BufferLocation);
    }
    void STDMETHODCALLTYPE SetGraphicsRootShaderResourceView(UINT RootParameterIndex,
                                                             D3D12_GPU_VIRTUAL_ADDRESS BufferLocation) override
    {
        return target->SetGraphicsRootShaderResourceView(RootParameterIndex, BufferLocation);
    }
    void STDMETHODCALLTYPE SetComputeRootUnorderedAccessView(UINT RootParameterIndex,
                                                             D3D12_GPU_VIRTUAL_ADDRESS BufferLocation) override
    {
        return target->SetComputeRootUnorderedAccessView(RootParameterIndex, BufferLocation);
    }
    void STDMETHODCALLTYPE SetGraphicsRootUnorderedAccessView(UINT RootParameterIndex,
                                                              D3D12_GPU_VIRTUAL_ADDRESS BufferLocation) override
    {
        return target->SetGraphicsRootUnorderedAccessView(RootParameterIndex, BufferLocation);
    }
    void STDMETHODCALLTYPE IASetIndexBuffer(const D3D12_INDEX_BUFFER_VIEW *pView) override
    {
        return target->IASetIndexBuffer(pView);
    }
    void STDMETHODCALLTYPE IASetVertexBuffers(UINT StartSlot, UINT NumViews,
                                              const D3D12_VERTEX_BUFFER_VIEW *pViews) override
    {
        return target->IASetVertexBuffers(StartSlot, NumViews, pViews);
    }
    void STDMETHODCALLTYPE SOSetTargets(UINT StartSlot, UINT NumViews,
                                        const D3D12_STREAM_OUTPUT_BUFFER_VIEW *pViews) override
    {
        return target->SOSetTargets(StartSlot, NumViews, pViews);
    }
    void STDMETHODCALLTYPE OMSetRenderTargets(UINT NumRenderTargetDescriptors,
                                              const D3D12_CPU_DESCRIPTOR_HANDLE *pRenderTargetDescriptors,
                                              BOOL RTsSingleHandleToDescriptorRange,
                                              const D3D12_CPU_DESCRIPTOR_HANDLE *pDepthStencilDescriptor) override
    {
        return target->OMSetRenderTargets(NumRenderTargetDescriptors, pRenderTargetDescriptors,
                                          RTsSingleHandleToDescriptorRange, pDepthStencilDescriptor);
    }
    void STDMETHODCALLTYPE ClearDepthStencilView(D3D12_CPU_DESCRIPTOR_HANDLE DepthStencilView,
                                                 D3D12_CLEAR_FLAGS ClearFlags, FLOAT Depth, UINT8 Stencil,
                                                 UINT NumRects, const D3D12_RECT *pRects) override
    {
        return target->ClearDepthStencilView(DepthStencilView, ClearFlags, Depth, Stencil, NumRects, pRects);
    }
    void STDMETHODCALLTYPE ClearRenderTargetView(D3D12_CPU_DESCRIPTOR_HANDLE RenderTargetView, const FLOAT ColorRGBA[4],
                                                 UINT NumRects, const D3D12_RECT *pRects) override
    {
        return target->ClearRenderTargetView(RenderTargetView, ColorRGBA, NumRects, pRects);
    }
    void STDMETHODCALLTYPE ClearUnorderedAccessViewUint(D3D12_GPU_DESCRIPTOR_HANDLE ViewGPUHandleInCurrentHeap,
                                                        D3D12_CPU_DESCRIPTOR_HANDLE ViewCPUHandle,
                                                        ID3D12Resource *pResource, const UINT Values[4], UINT NumRects,
                                                        const D3D12_RECT *pRects) override
    {
        return target->ClearUnorderedAccessViewUint(ViewGPUHandleInCurrentHeap, ViewCPUHandle, pResource, Values,
                                                    NumRects, pRects);
    }
    void STDMETHODCALLTYPE ClearUnorderedAccessViewFloat(D3D12_GPU_DESCRIPTOR_HANDLE ViewGPUHandleInCurrentHeap,
                                                         D3D12_CPU_DESCRIPTOR_HANDLE ViewCPUHandle,
                                                         ID3D12Resource *pResource, const FLOAT Values[4],
                                                         UINT NumRects, const D3D12_RECT *pRects) override
    {
        return target->ClearUnorderedAccessViewFloat(ViewGPUHandleInCurrentHeap, ViewCPUHandle, pResource, Values,
                                                     NumRects, pRects);
    }
    void STDMETHODCALLTYPE DiscardResource(ID3D12Resource *pResource, const D3D12_DISCARD_REGION *pRegion) override
    {
        return target->DiscardResource(pResource, pRegion);
    }
    void STDMETHODCALLTYPE BeginQuery(ID3D12QueryHeap *pQueryHeap, D3D12_QUERY_TYPE Type, UINT Index) override
    {
        return target->BeginQuery(pQueryHeap, Type, Index);
    }
    void STDMETHODCALLTYPE EndQuery(ID3D12QueryHeap *pQueryHeap, D3D12_QUERY_TYPE Type, UINT Index) override
    {
        return target->EndQuery(pQueryHeap, Type, Index);
    }
    void STDMETHODCALLTYPE ResolveQueryData(ID3D12QueryHeap *pQueryHeap, D3D12_QUERY_TYPE Type, UINT StartIndex,
                                            UINT NumQueries, ID3D12Resource *pDestinationBuffer,
                                            UINT64 AlignedDestinationBufferOffset) override
    {
        return target->ResolveQueryData(pQueryHeap, Type, StartIndex, NumQueries, pDestinationBuffer,
                                        AlignedDestinationBufferOffset);
    }
    void STDMETHODCALLTYPE SetPredication(ID3D12Resource *pBuffer, UINT64 AlignedBufferOffset,
                                          D3D12_PREDICATION_OP Operation) override
    {
        return target->SetPredication(pBuffer, AlignedBufferOffset, Operation);
    }
    void STDMETHODCALLTYPE SetMarker(UINT Metadata, const void *pData, UINT Size) override
    {
        return target->SetMarker(Metadata, pData, Size);
    }
    void STDMETHODCALLTYPE BeginEvent(UINT Metadata, const void *pData, UINT Size) override
    {
        return target->BeginEvent(Metadata, pData, Size);
    }
    void STDMETHODCALLTYPE EndEvent(void) override
    {
        return target->EndEvent();
    }
    void STDMETHODCALLTYPE ExecuteIndirect(ID3D12CommandSignature *pCommandSignature, UINT MaxCommandCount,
                                           ID3D12Resource *pArgumentBuffer, UINT64 ArgumentBufferOffset,
                                           ID3D12Resource *pCountBuffer, UINT64 CountBufferOffset) override
    {
        return target->ExecuteIndirect(pCommandSignature, MaxCommandCount, pArgumentBuffer, ArgumentBufferOffset,
                                       pCountBuffer, CountBufferOffset);
    }
};
