.class public abstract Lr8/VmLoudBase;
.super Ljava/lang/Object;

.field private final a:Lr8/VmLoud;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    new-instance v0, Lr8/VmLoud;
    invoke-direct {v0}, Lr8/VmLoud;-><init>()V
    iput-object v0, p0, Lr8/VmLoudBase;->a:Lr8/VmLoud;
    return-void
.end method
