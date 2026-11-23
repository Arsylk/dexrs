.class public final enum Lh1;
.super Ljava/lang/Enum;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# static fields
.field public static final enum a:Lh1;


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    new-instance v0, Lh1;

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
    sput-object v0, Lh1;->a:Lh1;

    .line 10
    .line 11
    return-void
.end method
