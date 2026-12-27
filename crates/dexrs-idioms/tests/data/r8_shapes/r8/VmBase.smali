.class public abstract Lr8/VmBase;
.super Ljava/lang/Object;

.field private final a:Lr8/VmImpl;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    new-instance v0, Lr8/VmImpl;
    invoke-direct {v0}, Lr8/VmImpl;-><init>()V
    iput-object v0, p0, Lr8/VmBase;->a:Lr8/VmImpl;
    return-void
.end method
