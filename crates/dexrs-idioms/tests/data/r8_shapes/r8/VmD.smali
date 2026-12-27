.class public final Lr8/VmD;
.super Lr8/VmLoudBase;

.field private final f:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-static {p1}, Lr8/VmChk;->i(Ljava/lang/Object;)V
    invoke-direct {p0}, Lr8/VmLoudBase;-><init>()V
    iput-object p1, p0, Lr8/VmD;->f:Ljava/lang/String;
    return-void
.end method
