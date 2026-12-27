.class public final Lr8/VmC;
.super Lr8/VmBase;

.field private final f:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-static {p1}, Lr8/VmChk;->i(Ljava/lang/Object;)V
    invoke-direct {p0}, Lr8/VmBase;-><init>()V
    iput-object p1, p0, Lr8/VmC;->f:Ljava/lang/String;
    return-void
.end method
