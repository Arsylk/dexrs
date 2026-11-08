.class public final Lr8/Outer$Leak;
.super Lr8/Base;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/Outer;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x11
    name = "Leak"
.end annotation

.field public final synthetic b:Lr8/Outer;

.method public constructor <init>(Lr8/Outer;)V
    .registers 2
    iput-object p1, p0, Lr8/Outer$Leak;->b:Lr8/Outer;
    invoke-direct {p0}, Lr8/Base;-><init>()V
    return-void
.end method
