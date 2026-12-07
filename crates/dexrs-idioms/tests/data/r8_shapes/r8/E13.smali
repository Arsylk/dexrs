.class public final enum Lr8/E13;
.super Ljava/lang/Enum;

.field public static final synthetic A00:[Lr8/E13;

.field public static final enum A01:Lr8/E13;

.method public static constructor <clinit>()V
    .registers 7
    const-string v1, "A01"
    const/4 v0, 0x0
    invoke-static {v1, v0}, Lr8/E13;->A00(Ljava/lang/String;I)Lr8/E13;
    move-result-object v4
    sput-object v4, Lr8/E13;->A01:Lr8/E13;
    const-string v1, "SECOND"
    const/4 v0, 0x1
    invoke-static {v1, v0}, Lr8/E13;->A00(Ljava/lang/String;I)Lr8/E13;
    move-result-object v5
    const-string v1, "THIRD"
    const/4 v0, 0x2
    invoke-static {v1, v0}, Lr8/E13;->A00(Ljava/lang/String;I)Lr8/E13;
    move-result-object v6
    const/4 v0, 0x3
    new-array v3, v0, [Lr8/E13;
    filled-new-array {v4, v5}, [Lr8/E13;
    move-result-object v2
    const/4 v0, 0x0
    const/4 v1, 0x2
    invoke-static {v2, v0, v3, v0, v1}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V
    filled-new-array {v6}, [Lr8/E13;
    move-result-object v2
    const/4 v1, 0x1
    const/4 v4, 0x2
    invoke-static {v2, v0, v3, v4, v1}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V
    sput-object v3, Lr8/E13;->A00:[Lr8/E13;
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public static A00(Ljava/lang/String;I)Lr8/E13;
    .registers 3
    new-instance v0, Lr8/E13;
    invoke-direct {v0, p0, p1}, Lr8/E13;-><init>(Ljava/lang/String;I)V
    return-object v0
.end method
