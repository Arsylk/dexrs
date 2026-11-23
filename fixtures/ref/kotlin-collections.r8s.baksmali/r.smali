.class public final enum Lr;
.super Ljava/lang/Enum;
.source "r8-map-id-7e13a2c9894addfdc1eaeda5625ffa9d2b19fbf41ebf217b9b60124e63531c6e"


# static fields
.field public static final enum a:Lr;


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    new-instance v0, Lr;

    .line 2
    .line 3
    const-string v1, "COROUTINE_SUSPENDED"

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    invoke-direct {v0, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 7
    .line 8
    .line 9
    sput-object v0, Lr;->a:Lr;

    .line 10
    .line 11
    return-void
.end method
