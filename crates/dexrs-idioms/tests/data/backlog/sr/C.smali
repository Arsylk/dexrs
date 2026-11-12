.class public Lsr/C;
.super Lsr/S;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lsr/S;-><init>()V
    return-void
.end method

.method public m(I)V
    .registers 2
    return-void
.end method

.method public m$2(I)V
    .registers 2
    return-void
.end method

.method public static callA(Lsr/C;I)V
    .registers 2
    invoke-super {p0, p1}, Lsr/S;->m(I)V
    return-void
.end method

.method public static callB(Lsr/C;I)V
    .registers 2
    invoke-super {p0, p1}, Lsr/S;->m$2(I)V
    return-void
.end method
