.class public final Lfx/kotlin/compose/ComposableSingletons$ComposeKt;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# annotations
.annotation runtime Lkotlin/Metadata;
    k = 0x3
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field public static final INSTANCE:Lfx/kotlin/compose/ComposableSingletons$ComposeKt;

.field public static final a:Le0;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 1
    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$ComposeKt;

    .line 2
    .line 3
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$ComposeKt;->INSTANCE:Lfx/kotlin/compose/ComposableSingletons$ComposeKt;

    .line 7
    .line 8
    new-instance v0, Lf0;

    .line 9
    .line 10
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    .line 11
    .line 12
    .line 13
    new-instance v1, Le0;

    .line 14
    .line 15
    const v2, -0x705ded35

    .line 16
    .line 17
    .line 18
    const/4 v3, 0x0

    .line 19
    invoke-direct {v1, v2, v3, v0}, Le0;-><init>(IZLjava/lang/Object;)V

    .line 20
    .line 21
    .line 22
    sput-object v1, Lfx/kotlin/compose/ComposableSingletons$ComposeKt;->a:Le0;

    .line 23
    .line 24
    return-void
.end method
