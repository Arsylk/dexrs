.class public interface abstract annotation Lfx/smali/misc/Inner;
.super Ljava/lang/Object;
.source "Inner.smali"

# interfaces
.implements Ljava/lang/annotation/Annotation;


# annotations
.annotation system Ldalvik/annotation/AnnotationDefault;
    value = .subannotation Lfx/smali/misc/Inner;
        ids = {}
        name = "inner"
    .end subannotation
.end annotation

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/smali/misc/Misc;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x2609
    name = "Inner"
.end annotation


# virtual methods
.method public abstract ids()[I
.end method

.method public abstract name()Ljava/lang/String;
.end method
