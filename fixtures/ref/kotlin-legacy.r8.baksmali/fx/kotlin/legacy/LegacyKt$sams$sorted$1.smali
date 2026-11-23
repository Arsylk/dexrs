.class final Lfx/kotlin/legacy/LegacyKt$sams$sorted$1;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Ljava/util/Comparator;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/legacy/LegacyKt;->sams(I)Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<T:",
        "Ljava/lang/Object;",
        ">",
        "Ljava/lang/Object;",
        "Ljava/util/Comparator;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0010\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\u000e\n\u0002\u0008\u0003\u0010\u0000\u001a\u00020\u00012\u000e\u0010\u0002\u001a\n \u0004*\u0004\u0018\u00010\u00030\u00032\u000e\u0010\u0005\u001a\n \u0004*\u0004\u0018\u00010\u00030\u0003H\n\u00a2\u0006\u0002\u0008\u0006"
    }
    d2 = {
        "<anonymous>",
        "",
        "x",
        "",
        "kotlin.jvm.PlatformType",
        "y",
        "compare"
    }
    k = 0x3
    mv = {
        0x2,
        0x0,
        0x0
    }
    xi = 0x530
.end annotation


# static fields
.field public static final INSTANCE:Lfx/kotlin/legacy/LegacyKt$sams$sorted$1;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lfx/kotlin/legacy/LegacyKt$sams$sorted$1<",
            "TT;>;"
        }
    .end annotation
.end field


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/legacy/LegacyKt$sams$sorted$1;

    invoke-direct {v0}, Lfx/kotlin/legacy/LegacyKt$sams$sorted$1;-><init>()V

    sput-object v0, Lfx/kotlin/legacy/LegacyKt$sams$sorted$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$sams$sorted$1;

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public bridge synthetic compare(Ljava/lang/Object;Ljava/lang/Object;)I
    .registers 3

    .line 51
    check-cast p1, Ljava/lang/String;

    check-cast p2, Ljava/lang/String;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/legacy/LegacyKt$sams$sorted$1;->compare(Ljava/lang/String;Ljava/lang/String;)I

    move-result p0

    return p0
.end method

.method public final compare(Ljava/lang/String;Ljava/lang/String;)I
    .registers 3

    .line 51
    invoke-virtual {p1}, Ljava/lang/String;->length()I

    move-result p0

    invoke-virtual {p2}, Ljava/lang/String;->length()I

    move-result p1

    sub-int/2addr p0, p1

    return p0
.end method
