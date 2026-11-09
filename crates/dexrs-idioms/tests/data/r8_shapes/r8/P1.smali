.class public Lr8/P1;
.super Lr8/StrBase;

.method public constructor <init>(Landroid/os/Parcel;)V
    .registers 3
    invoke-virtual {p1}, Landroid/os/Parcel;->readString()Ljava/lang/String;
    move-result-object v0
    invoke-static {v0}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    invoke-direct {p0, v0}, Lr8/StrBase;-><init>(Ljava/lang/String;)V
    return-void
.end method
