.class public final Lfx/r8test/CallerA;
.super Ljava/lang/Object;

.method public static useAll(IILjava/lang/String;Ljava/lang/String;Ljava/lang/Object;)I
    .registers 7
    invoke-static {p0, p1}, Lfx/r8test/O$$ExternalSyntheticOutline0;->m0(II)I
    move-result v0
    invoke-static {p2, p3}, Lfx/r8test/O$$ExternalSyntheticOutline0;->m1(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    invoke-static {p2}, Lfx/r8test/O$$ExternalSyntheticOutline0;->m2(Ljava/lang/String;)V
    invoke-static {p0}, Lfx/r8test/O$$ExternalSyntheticOutline0;->m3(I)I
    move-result v1
    add-int/2addr v0, v1
    invoke-static {p4}, Lfx/r8test/O$$ExternalSyntheticOutline0;->m4(Ljava/lang/Object;)I
    move-result v1
    add-int/2addr v0, v1
    invoke-static {p2}, Lfx/r8test/O$$ExternalSyntheticOutline0;->m5(Ljava/lang/String;)I
    move-result v1
    add-int/2addr v0, v1
    invoke-static {p0}, Lfx/r8test/O$$ExternalSyntheticOutline0;->m6(I)I
    move-result v1
    add-int/2addr v0, v1
    invoke-static {p0, p1}, Lfx/r8test/SingleCaller;->onlyOne(II)I
    move-result v1
    add-int/2addr v0, v1
    invoke-static {p0, p1}, Lfx/r8test/NonSynthHelper;->helper(II)I
    move-result v1
    add-int/2addr v0, v1
    invoke-static {p0, p1}, Lfx/r8test/O$$ExternalSyntheticOutline0;->m7(II)I
    move-result v1
    add-int/2addr v0, v1
    return v0
.end method
