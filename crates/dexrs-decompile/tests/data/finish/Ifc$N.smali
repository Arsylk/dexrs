.class public Lt/Ifc$N;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lt/Ifc;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "N"
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# invoke-super on another object than `this` has no Java form.
.method public m(Lt/Ifc$N;)I
    .registers 3
    invoke-super {p1}, Ljava/lang/Object;->hashCode()I
    move-result v0
    return v0
.end method
