.class final Lfx/kotlin/jvmdisable/DefaultsKt$useAll$m$1;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lfx/kotlin/jvmdisable/Mapper;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/jvmdisable/DefaultsKt;->useAll()Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.annotation runtime Lkotlin/Metadata;
    k = 0x3
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x530
.end annotation


# static fields
.field public static final INSTANCE:Lfx/kotlin/jvmdisable/DefaultsKt$useAll$m$1;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/jvmdisable/DefaultsKt$useAll$m$1;

    invoke-direct {v0}, Lfx/kotlin/jvmdisable/DefaultsKt$useAll$m$1;-><init>()V

    sput-object v0, Lfx/kotlin/jvmdisable/DefaultsKt$useAll$m$1;->INSTANCE:Lfx/kotlin/jvmdisable/DefaultsKt$useAll$m$1;

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final map(I)I
    .registers 2

    mul-int/lit8 p1, p1, 0x3

    return p1
.end method

.method public bridge twice(I)I
    .registers 2

    .line 88
    invoke-static {p0, p1}, Lfx/kotlin/jvmdisable/Mapper$DefaultImpls;->twice(Lfx/kotlin/jvmdisable/Mapper;I)I

    move-result p0

    return p0
.end method
