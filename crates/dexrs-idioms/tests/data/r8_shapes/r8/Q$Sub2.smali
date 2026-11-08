.class public Lr8/Q$Sub2;
.super Lr8/Q$In;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/Q;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Sub2"
.end annotation

.method public constructor <init>(Lr8/Q;)V
    .registers 2
    invoke-static {p1}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    invoke-direct {p0, p1}, Lr8/Q$In;-><init>(Lr8/Q;)V
    return-void
.end method
