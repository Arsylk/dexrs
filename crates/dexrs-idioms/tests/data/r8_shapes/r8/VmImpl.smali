.class public final Lr8/VmImpl;
.super Ljava/lang/Object;

.field private final a:Ljava/util/Map;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    new-instance v0, Ljava/util/LinkedHashMap;
    invoke-direct {v0}, Ljava/util/LinkedHashMap;-><init>()V
    iput-object v0, p0, Lr8/VmImpl;->a:Ljava/util/Map;
    return-void
.end method
