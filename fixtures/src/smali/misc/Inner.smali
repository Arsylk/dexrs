# Nested annotation class, also used as a member class of Misc.
.class public abstract interface annotation Lfx/smali/misc/Inner;
.super Ljava/lang/Object;
.implements Ljava/lang/annotation/Annotation;
.source "Inner.smali"

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/smali/misc/Misc;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x2609
    name = "Inner"
.end annotation

.annotation system Ldalvik/annotation/AnnotationDefault;
    value = .subannotation Lfx/smali/misc/Inner;
        name = "inner"
        ids = {}
    .end subannotation
.end annotation

.method public abstract name()Ljava/lang/String;
.end method

.method public abstract ids()[I
.end method
