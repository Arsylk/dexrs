.class public final Lfx/kotlin/generics/Pipeline;
.super Ljava/lang/Object;
.source "Generics.kt"

# interfaces
.implements Lfx/kotlin/generics/Converter;


# annotations
.annotation system Ldalvik/annotation/Signature;
    value = {
        "<A:",
        "Ljava/lang/Object;",
        "B:",
        "Ljava/lang/Object;",
        "C:",
        "Ljava/lang/Object;",
        ">",
        "Ljava/lang/Object;",
        "Lfx/kotlin/generics/Converter<",
        "TA;TC;>;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0010\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0018\u0002\n\u0002\u0008\u0007\u0018\u0000*\u0004\u0008\u0000\u0010\u0001*\u0004\u0008\u0001\u0010\u0002*\u0004\u0008\u0002\u0010\u00032\u000e\u0012\u0004\u0012\u0002H\u0001\u0012\u0004\u0012\u0002H\u00030\u0004B/\u0012\u0012\u0010\u0005\u001a\u000e\u0012\u0004\u0012\u00028\u0000\u0012\u0004\u0012\u00028\u00010\u0004\u0012\u0012\u0010\u0006\u001a\u000e\u0012\u0004\u0012\u00028\u0001\u0012\u0004\u0012\u00028\u00020\u0004\u00a2\u0006\u0004\u0008\u0007\u0010\u0008J\u0015\u0010\t\u001a\u00028\u00022\u0006\u0010\n\u001a\u00028\u0000H\u0016\u00a2\u0006\u0002\u0010\u000bR\u001a\u0010\u0005\u001a\u000e\u0012\u0004\u0012\u00028\u0000\u0012\u0004\u0012\u00028\u00010\u0004X\u0082\u0004\u00a2\u0006\u0002\n\u0000R\u001a\u0010\u0006\u001a\u000e\u0012\u0004\u0012\u00028\u0001\u0012\u0004\u0012\u00028\u00020\u0004X\u0082\u0004\u00a2\u0006\u0002\n\u0000"
    }
    d2 = {
        "Lfx/kotlin/generics/Pipeline;",
        "A",
        "B",
        "C",
        "Lfx/kotlin/generics/Converter;",
        "first",
        "second",
        "<init>",
        "(Lfx/kotlin/generics/Converter;Lfx/kotlin/generics/Converter;)V",
        "convert",
        "a",
        "(Ljava/lang/Object;)Ljava/lang/Object;"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# instance fields
.field private final first:Lfx/kotlin/generics/Converter;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lfx/kotlin/generics/Converter<",
            "TA;TB;>;"
        }
    .end annotation
.end field

.field private final second:Lfx/kotlin/generics/Converter;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lfx/kotlin/generics/Converter<",
            "TB;TC;>;"
        }
    .end annotation
.end field


# direct methods
.method public constructor <init>(Lfx/kotlin/generics/Converter;Lfx/kotlin/generics/Converter;)V
    .registers 4
    .param p1, "first"    # Lfx/kotlin/generics/Converter;
    .param p2, "second"    # Lfx/kotlin/generics/Converter;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lfx/kotlin/generics/Converter<",
            "TA;TB;>;",
            "Lfx/kotlin/generics/Converter<",
            "TB;TC;>;)V"
        }
    .end annotation

    const-string v0, "first"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const-string v0, "second"

    invoke-static {p2, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 101
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/generics/Pipeline;->first:Lfx/kotlin/generics/Converter;

    iput-object p2, p0, Lfx/kotlin/generics/Pipeline;->second:Lfx/kotlin/generics/Converter;

    return-void
.end method


# virtual methods
.method public convert(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4
    .param p1, "a"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(TA;)TC;"
        }
    .end annotation

    .line 102
    iget-object v0, p0, Lfx/kotlin/generics/Pipeline;->second:Lfx/kotlin/generics/Converter;

    iget-object v1, p0, Lfx/kotlin/generics/Pipeline;->first:Lfx/kotlin/generics/Converter;

    invoke-interface {v1, p1}, Lfx/kotlin/generics/Converter;->convert(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    invoke-interface {v0, v1}, Lfx/kotlin/generics/Converter;->convert(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method
