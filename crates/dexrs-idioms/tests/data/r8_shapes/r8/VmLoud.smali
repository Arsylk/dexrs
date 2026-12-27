.class public final Lr8/VmLoud;
.super Ljava/lang/Object;

.field private final a:Ljava/util/Map;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    new-instance v0, Ljava/util/LinkedHashMap;
    invoke-direct {v0}, Ljava/util/LinkedHashMap;-><init>()V
    iput-object v0, p0, Lr8/VmLoud;->a:Ljava/util/Map;
    return-void
.end method

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x0
    invoke-static {v0}, Ljava/lang/System;->exit(I)V
    return-void
.end method
